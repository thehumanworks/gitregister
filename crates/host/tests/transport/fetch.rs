//! What a fetch leaves as it was, what it transfers, and its other results.

use register_core::ids::CommitId;
use register_core::sync::transport::{Ask, Change, RemoteRef, Seen};
use register_host::transport::{End, Fetched, NoAnswer, TransportError, Wanted};
use register_host::{Host, HostError, Limits, Locked, StoreError};

use crate::support::git;
use crate::{Field, LEDGER, PROJECT, assert_same, each_git, origin, script, session, wait_until};

// REQ-STORE-004, REQ-STORE-003, REQ-SYNC-006, REQ-SYNC-009: acceptance (a) and (i), over the protocol and by path.
#[test]
fn a_fetch_leaves_the_code_repository_as_it_was() {
    each_git(|program| {
        for format in ["sha1", "sha256"] {
            let field = Field::new(program, format);
            let mut a = field.clone("a");
            let first = a.commit(&[("one", "1\n"), ("two", PROJECT)], &[]);
            let second = a.commit(&[("one", "1\n"), ("three", "3\n")], &[&first]);
            a.publish(&first, None);
            a.publish(&second, Some(&first));
            // Nobody has these yet, and nothing here asks for them.
            git(&field.remote, &["tag", "new", "main"]);
            git(&field.remote, &["branch", "new", "main"]);

            let mut b = field.clone("b");
            git(
                &b.code,
                &["worktree", "add", "-q", "--detach", &field.at("linked")],
            );
            for (code, url) in [
                ("b", field.url()),
                ("linked", field.url()),
                ("b", field.remote.clone()),
            ] {
                git(&b.code, &["remote", "set-url", "origin", &url]);
                let before = b.footprint();
                let mut here = field.open(&field.at(code));
                assert_eq!(here.fetch_ledger(None), second);
                assert_same(&before, &b.footprint());
                let has_fetch_head = before.files.keys().any(|path| path.ends_with("FETCH_HEAD"));
                assert!(!has_fetch_head);
                assert_eq!(here.layout.store(), b.layout.store());
                std::fs::remove_dir_all(b.layout.register()).unwrap();
            }
            b = field.open(&b.code);
            // The commits are nowhere but in the store.
            let command = [
                "cat-file",
                "--batch-all-objects",
                "--batch-check=%(objectname)",
            ];
            let all = git(&b.code, &command);
            assert!(!all.contains(first.as_str()) && !all.contains(second.as_str()));
        }
    });
}

// REQ-NFR-004: acceptance (c). The remote is told what the store has, in a shallow clone too, and not what the clone has.
#[test]
fn a_second_fetch_transfers_only_what_is_new() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let old: Vec<(String, String)> = (0..20)
            .map(|n| (format!("r{n:02}"), format!("{n}\n")))
            .collect();
        let mut files: Vec<(&str, &str)> =
            old.iter().map(|(name, text)| (&**name, &**text)).collect();
        let first = a.commit(&files, &[]);
        a.publish(&first, None);
        for (name, options) in [
            ("full", &[][..]),
            ("shallow", &["--depth=1"][..]),
            ("partial", &["--filter=blob:none"][..]),
        ] {
            let mut b = field.clone_with(name, options);
            b.fetch_ledger(None);
            // One commit, two trees and twenty files.
            assert_eq!(
                b.packs().iter().map(Vec::len).collect::<Vec<_>>(),
                [23],
                "{name}"
            );
        }
        files.push(("new", PROJECT));
        let second = a.commit(&files, &[&first]);
        a.publish(&second, Some(&first));
        for name in ["full", "shallow", "partial"] {
            let mut b = field.open(&field.at(name));
            let before = b.packs();
            assert_eq!(b.fetch_ledger(Some(&first)), second);
            let after = b.packs();
            let new: Vec<_> = after.iter().filter(|pack| !before.contains(pack)).collect();
            assert_eq!(new.len(), 1, "{name}");
            let is_new = |id: &&String| !before.iter().any(|pack| pack.contains(id));
            let count = new[0].iter().filter(is_new).count();
            // The commit, its two trees and the file. Git adds the old tree that it sent the difference to.
            assert_eq!(count, 4, "{name}");
            assert!(new[0].len() <= 5, "{name}: {}", new[0].len());
        }
    });
}

// REQ-STORE-004: beside the tip, what the refs of the code repository have is not offered. The remote would leave it out,
// and it would have to be copied from there in a second pack.
#[test]
fn only_the_tip_is_offered() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let first = a.commit(&[("one", "1\n")], &[]);
        a.publish(&first, None);
        let mut b = field.clone("b");
        b.fetch_ledger(None);
        let second = a.commit(&[("one", "1\n"), ("two", "2\n")], &[&first]);
        a.publish(&second, Some(&first));
        let by_hand = format!("{LEDGER}:refs/kept/ledger");
        git(&b.code, &["fetch", "-q", "origin", &by_hand]);
        let files = [("one", "1\n"), ("two", "2\n"), ("three", "3\n")];
        let third = a.commit(&files, &[&second]);
        a.publish(&third, Some(&second));

        let before = b.packs();
        assert_eq!(b.fetch_ledger(Some(&first)), third);
        let after = b.packs();
        let new: Vec<_> = after.iter().filter(|pack| !before.contains(pack)).collect();
        assert_eq!(new.len(), 1);
        assert!(new[0].iter().any(|id| id == second.as_str()));
    });
}

// REQ-SYNC-005: what the remote has can change between the look and the fetch.
#[test]
fn a_ref_that_changed_since_the_look_is_told_apart() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (mut a, mut b) = (field.clone("a"), field.clone("b"));
        let one = a.commit(&[("one", "1\n")], &[]);
        let two = a.commit(&[("one", "2\n")], &[]);
        let (ledger, name) = (RemoteRef::ledger(), session('7'));
        assert_eq!(b.fetch(&name, &one, None), Ok(Fetched::Missing));
        assert_eq!(b.fetch(&name, &one, Some(&two)), Ok(Fetched::Missing));

        assert_eq!(
            a.push_one(Change::write(name.clone(), one.clone(), None)),
            End::Taken
        );
        assert_eq!(b.fetch(&name, &two, None), Ok(Fetched::Moved));
        assert_eq!(b.fetch(&name, &one, None), Ok(Fetched::Whole));
        b.assert_whole(&one);

        // A ledger that went on contains what the look showed.
        a.publish(&one, None);
        let next = a.commit(&[("one", "1\n"), ("two", "2\n")], &[&one]);
        a.publish(&next, Some(&one));
        let mut c = field.clone("c");
        assert_eq!(c.fetch(&ledger, &one, None), Ok(Fetched::Whole));
        c.assert_whole(&one);
        c.assert_whole(&next);
    });
}

// REQ-SYNC-005, REQ-SYNC-007, DECISIONS D93: Git brings what the ref has now. That the store had the commit of the look before, or
// that the code repository has it, says nothing about what was brought, so the caller looks again.
#[test]
fn a_commit_that_was_here_before_is_not_taken_for_what_came() {
    each_git(|program| {
        for name in [session('7'), RemoteRef::ledger()] {
            let field = Field::new(program, "sha1");
            let (mut a, mut b) = (field.clone("a"), field.clone("b"));
            let one = a.commit(&[("one", "1\n")], &[]);
            // One that replaced it, and one that continues it.
            let nexts = [
                a.commit(&[("one", "2\n")], &[]),
                a.commit(&[("one", "1\n"), ("two", "2\n")], &[&one]),
            ];
            let points = |to: &CommitId| {
                crate::git(&field.remote, &["update-ref", name.as_str(), to.as_str()]);
            };
            for next in [&one, &nexts[0], &nexts[1]] {
                let change = Change::write(session('8'), next.clone(), None);
                assert_eq!(a.push_one(change), End::Taken);
                let gone = Change::delete(session('8'), next.clone()).unwrap();
                points(next);
                assert_eq!(a.push_one(gone), End::Taken);
            }
            // In the store.
            points(&one);
            assert_eq!(b.fetch(&name, &one, None), Ok(Fetched::Whole));
            assert_eq!(b.fetch(&name, &one, None), Ok(Fetched::Whole));
            for next in &nexts {
                points(next);
                assert_eq!(b.fetch(&name, &one, None), Ok(Fetched::Moved));
                assert_eq!(b.fetch(&name, next, None), Ok(Fetched::Whole));
                b.assert_whole(next);
            }
            // In the code repository alone.
            let mut c = field.clone("c");
            points(&one);
            let by_hand = format!("{}:refs/byhand/one", name.as_str());
            crate::git(&c.code, &["fetch", "-q", "origin", &by_hand]);
            points(&nexts[0]);
            assert_eq!(c.fetch(&name, &one, None), Ok(Fetched::Moved));
            points(&one);
            assert_eq!(c.fetch(&name, &one, None), Ok(Fetched::Whole));
            c.assert_whole(&one);
        }
    });
}

// REQ-SYNC-006, REQ-SYNC-007, DECISIONS D93: what the model `sharing/OnDemand.tla` takes from Git (the report of its third round, section
// 2). By its ID Git brings a commit or fails, whatever the ref has by then: with protocols 0 and 1 the remote refuses one that no
// ref has any more, with protocol 2 only when it has thrown the objects away. This fails when a Git changes its mind.
#[test]
fn a_fetch_by_id_brings_that_commit_or_fails() {
    each_git(|program| {
        for format in ["sha1", "sha256"] {
            let field = Field::new(program, format);
            let name = session('7');
            let make = |text: &str, parents: &[&CommitId]| {
                crate::make_commit(&field.remote, &[("one", text)], parents)
            };
            let (one, other) = (make("1\n", &[]), make("2\n", &[]));
            let child = make("3\n", &[&one]);
            let points = |to: Option<&CommitId>| {
                let delete = ["update-ref", "-d", name.as_str()];
                match to {
                    Some(to) => git(&field.remote, &["update-ref", name.as_str(), to.as_str()]),
                    None => git(&field.remote, &delete),
                }
            };
            for protocol in ["0", "1", "2"] {
                let clone = |kind: &str| {
                    let clone = field.clone(&format!("{kind}-{protocol}"));
                    git(&clone.code, &["config", "protocol.version", protocol]);
                    // A branch with the ID for its name leads to something else.
                    git(&clone.code, &["branch", one.as_str(), "HEAD"]);
                    clone
                };
                let holds = |clone: &crate::Clone, id: &CommitId| {
                    let ids = git(
                        &clone.layout.store(),
                        &[
                            "cat-file",
                            "--batch-all-objects",
                            "--batch-check=%(objectname)",
                        ],
                    );
                    ids.contains(id.as_str())
                };
                points(Some(&one));
                let mut same = clone("same");
                let before = same.footprint();
                assert_eq!(same.fetch_commit(&name, &one), Ok(Fetched::Whole));
                same.assert_whole(&one);
                assert_same(&before, &same.footprint());
                // One that is below the ref, one that it has no more, and one when it is gone.
                for (now, ended) in [
                    (Some(&child), Fetched::Moved),
                    (Some(&other), Fetched::Moved),
                    (None, Fetched::Missing),
                ] {
                    points(now);
                    let mut moved = clone(&format!(
                        "moved-{:.4}",
                        now.map_or("gone", |now| now.as_str())
                    ));
                    let is_given = protocol == "2";
                    let expected = if is_given { Fetched::Whole } else { ended };
                    let told = format!("{format} {protocol} {now:?}");
                    assert_eq!(moved.fetch_commit(&name, &one), Ok(expected), "{told}");
                    assert_eq!(holds(&moved, &one), is_given, "{told}");
                    // What the ref has did not come.
                    assert!(!now.is_some_and(|now| holds(&moved, now)), "{told}");
                }
                // What is here whole is asked of nobody: in the store, and among the code.
                points(Some(&one));
                let code = clone("code");
                let by_hand = format!("{}:refs/kept/one", name.as_str());
                git(&code.code, &["fetch", "-q", "origin", &by_hand]);
                for mut here in [same, code] {
                    git(
                        &here.code,
                        &["remote", "set-url", "origin", &field.at("nowhere")],
                    );
                    assert_eq!(here.fetch_commit(&name, &one), Ok(Fetched::Whole));
                    here.assert_whole(&one);
                }
                // Where the code repository has a part of it, everything comes.
                points(Some(&child));
                for (kind, option) in [("shallow", "--depth=1"), ("partial", "--filter=blob:none")]
                {
                    let mut part = clone(kind);
                    let by_hand = ["fetch", "-q", option, "origin", &by_hand];
                    git(&part.code, &by_hand);
                    assert_eq!(
                        part.fetch_commit(&name, &child),
                        Ok(Fetched::Whole),
                        "{kind}"
                    );
                    part.assert_whole(&child);
                }
            }
            // The remote has thrown it away.
            points(None);
            git(&field.remote, &["prune", "--expire=now"]);
            for protocol in ["0", "1", "2"] {
                let mut late = field.clone(&format!("late-{protocol}"));
                git(&late.code, &["config", "protocol.version", protocol]);
                assert_eq!(late.fetch_commit(&name, &one), Ok(Fetched::Missing));
            }
        }
    });
}

// REQ-SYNC-009, REQ-NFR-009: that a remote gives no answer is a result of its own.
#[test]
fn a_remote_that_gives_no_answer_says_why() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let ask = [Ask::Ref(RemoteRef::ledger())];
        let why = |error| match error {
            TransportError::Unreachable { why, words } => {
                assert!(!crate::passed(&words).is_empty());
                why
            }
            other => panic!("{other:?}"),
        };
        // A helper that asks for a password as the one for https does. Nobody is there to be asked.
        let asks =
            "read line; printf 'protocol=https\\nhost=x\\n\\n' | git credential fill >&2; exit 128";
        script(&field.at("bin/git-remote-asks"), asks);
        let path = format!("{}:{}", field.at("bin"), field.path());
        let mut a = field.open_with(&a.code, &[("PATH", &path)]);
        for (url, expected) in [
            (field.at("nowhere"), NoAnswer::NoRepository),
            (
                format!("file://{}", field.at("nowhere")),
                NoAnswer::NoRepository,
            ),
            ("asks::x".to_string(), NoAnswer::PasswordWanted),
            ("no-such-helper::x".to_string(), NoAnswer::Other),
        ] {
            git(&a.code, &["config", "remote.origin.url", &url]);
            assert_eq!(why(a.look(&ask).unwrap_err()), expected, "{url}");
            let fetched = a.fetch(&RemoteRef::ledger(), &one, None);
            assert_eq!(why(fetched.unwrap_err()), expected, "{url}");
            let change = Change::write(RemoteRef::ledger(), one.clone(), None);
            assert_eq!(why(a.push(&[change]).unwrap_err()), expected, "{url}");
        }
        // Nothing asked needs no remote.
        assert_eq!(a.look(&[]), Ok(Seen::default()));
    });
}

// REQ-NFR-009: the remote itself has lost a file.
#[test]
fn a_remote_that_cannot_send_all_is_an_error() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "lost\n")], &[]);
        a.publish(&one, None);
        let blob = git(
            &field.remote,
            &["rev-parse", &format!("{LEDGER}:records/one")],
        );
        let (start, rest) = blob.trim_end().split_at(2);
        std::fs::remove_file(format!("{}/objects/{start}/{rest}", field.remote)).unwrap();
        let mut b = field.clone("b");
        let before = b.footprint();
        for tip in [None, Some(&one)] {
            let failed = b.fetch(&RemoteRef::ledger(), &one, tip).unwrap_err();
            let TransportError::NotFetched { commit, words } = failed else {
                panic!("{failed:?}");
            };
            assert_eq!(commit, one);
            assert!(!crate::passed(&words).is_empty());
        }
        assert_same(&before, &b.footprint());
    });
}

// REQ-STORE-007, DECISIONS D31: a fetch writes to the store, so another writer keeps it out, and whatever Git started for
// it has the lock until it ends.
#[test]
fn a_fetch_has_the_lock_of_the_store() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        a.publish(&one, None);
        let name = RemoteRef::ledger();
        let wanted = Wanted {
            name: &name,
            commit: &one,
            tip: None,
        };
        let limits = Limits::default();
        let busy = a.transport().fetch(&origin(), wanted, Locked::Busy, limits);
        assert_eq!(busy, Err(TransportError::Store(StoreError::Busy)));

        // A Git whose fetch leaves a program behind that has its standard input until there is a file `go`.
        let (real, go) = (field.real_git(), field.at("go"));
        let body = format!(
            "for arg; do if [ \"$arg\" = fetch ]; then exec 3<&0
            (n=0; while [ ! -e '{go}' ] && [ $n -lt 3000 ]; do sleep 0.02; n=$((n + 1)); done) > /dev/null 2>&1 &
            fi; done; exec '{real}' \"$@\""
        );
        script(&field.at("bin/git"), &body);
        let path = format!("{}:{}", field.at("bin"), field.path());
        let mut a = field.open_with(&a.code, &[("PATH", &path)]);
        assert_eq!(a.fetch(&name, &one, None), Ok(Fetched::Whole));
        let mut other = field.host(&a.code, &[]);
        let lock = a.layout.lock();
        for _ in 0..3 {
            assert_eq!(other.try_lock(&lock), Ok(Locked::Busy));
        }
        std::fs::write(&go, "").unwrap();
        wait_until("the lock", || other.try_lock(&lock) == Ok(Locked::Held));
        // On a filesystem without locks there is none to give.
        let unlocked = a
            .transport()
            .fetch(&origin(), wanted, Locked::Unsupported, limits);
        assert_eq!(unlocked, Ok(Fetched::Whole));
    });
}

// REQ-STORE-001: without a store there is no place for the objects.
#[test]
fn without_a_store_nothing_is_fetched_or_pushed() {
    let field = Field::new("", "sha1");
    let mut a = field.clone("a");
    let one = a.commit(&[("one", "1\n")], &[]);
    a.publish(&one, None);
    std::fs::remove_dir_all(a.layout.store()).unwrap();
    let before = a.footprint();
    let no_store = || TransportError::Host(HostError::NoStore);
    let name = RemoteRef::ledger();
    assert_eq!(a.fetch(&name, &one, None), Err(no_store()));
    let change = Change::write(session('7'), one.clone(), None);
    assert_eq!(a.push(&[change]).unwrap_err(), no_store());
    // A look needs none.
    assert_eq!(a.ledger(), Some(one));
    assert_same(&before, &a.footprint());
}

// REQ-SYNC-007, REQ-NFR-008, DECISIONS D51: Git goes through a file, a tree and a tag as it does through a commit, and ends
// well. None of them is what a ref of the register names.
#[test]
fn what_is_no_commit_is_never_whole() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let change = Change::write(session('7'), one.clone(), None);
        assert_eq!(a.push_one(change), End::Taken);
        let part = |part: &str| {
            git(
                &field.remote,
                &["rev-parse", &format!("{}{part}", one.as_str())],
            )
        };
        let tag = format!(
            "object {}\ntype commit\ntag v\ntagger a <a@x> 1 +0000\n\nm\n",
            one.as_str()
        );
        let tag = crate::feed(&field.remote, &["mktag"], &tag);
        for (kind, id) in [
            ("tag", tag),
            ("tree", part("^{tree}")),
            ("blob", part(":records/one")),
        ] {
            let id = CommitId::new(id.trim_end()).unwrap();
            let not_commit = |name| TransportError::NotCommit {
                name,
                id: id.clone(),
            };
            // The remote has it at a ref, where a look shows it like any other; the ref of the session has a commit that
            // leads to it; and the code repository has it already, so that Git sends nothing.
            let ledger = RemoteRef::ledger();
            git(&field.remote, &["update-ref", ledger.as_str(), id.as_str()]);
            let direct = field.clone(&format!("direct-{kind}"));
            let copying = field.clone(&format!("copying-{kind}"));
            let by_hand = format!("{}:refs/kept/one", ledger.as_str());
            git(&copying.code, &["fetch", "-q", "origin", &by_hand]);
            for mut b in [direct, copying] {
                assert_eq!(b.ledger(), Some(id.clone()));
                let before = b.footprint();
                let fetched = b.fetch(&ledger, &id, None);
                assert_eq!(fetched, Err(not_commit(ledger.clone())), "{kind}");
                assert_same(&before, &b.footprint());
                if kind != "tag" {
                    let fetched = b.fetch(&session('7'), &id, None);
                    assert_eq!(fetched, Err(not_commit(session('7'))), "{kind}");
                }
            }
        }
    });
}
