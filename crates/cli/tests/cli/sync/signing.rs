//! `sync` while a key waits for a person (ARCHITECTURE section 5.5, "Signing"; DECISIONS D99). Each test carries a promise of the
//! model `verification/models/sharing/Signing.tla`, with a key of the test that waits until the test answers for it.

mod beside;
mod ends;
mod orders;
pub mod signer;
mod waiting;

use std::process::{Command, Stdio};
use std::rc::Rc;

use register_host::Host;

use self::signer::{Says, Signer, add_with_lock, no_directory, remove_unreachable};
use super::races::{after_reading, on_consent};
use super::*;
use crate::binary::PROGRAM;
use crate::make::link;
use crate::recorded::tombstone;
use crate::running::Running;
use crate::support::plain_env;

/// Runs a command in a clone as its user does, and checks that it did what was asked.
#[track_caller]
fn does(two: &Two, of: &Fixture, arguments: &[&str]) {
    let ran = run_on(arguments, Counted::new(of, &two.git).host());
    assert_eq!(ran.status, 0, "{arguments:?}: {} {}", ran.out, ran.err);
}

/// The records of a session on the remote, but for those that ask for its removal.
fn records_of(two: &Two, session: &str) -> Vec<String> {
    let mut all = two.records_on_remote();
    all.retain(|path| {
        let content = || git(&two.remote, &["show", &format!("{LEDGER_REF}:{path}")]);
        !path.starts_with("tombstones/") && content().contains(&format!("\"{session}\""))
    });
    all
}

fn has_records_of(two: &Two, session: &str) -> bool {
    !records_of(two, session).is_empty()
}

/// Publishes a session, and then links it to one more commit. Gives the records of it that the remote has.
fn with_another_link(two: &Two) -> Vec<String> {
    let commit = two.a.committed("another");
    git(&two.a.code, &["push", "-q", "origin", "main"]);
    two.a.did("codex:1", "one", 1, "HEAD~1");
    two.sync(&two.a, &[], 0);
    two.a.ok(&["link", &commit, "codex:1"]);
    records_of(two, "codex:1")
}

// REQ-LEDGER-004, model: Signing.NothingUnsignedLands. A key that says no, a program that signs nothing or writes rubbish and says
// nothing of it, and a key that is not there: nothing goes to that remote, and why is remembered.
#[test]
fn an_end_without_a_signature_publishes_nothing() {
    for git_program in gits() {
        for way in ["no", "nothing", "rubbish", "no key"] {
            let (two, signer) = Two::signing("all", &git_program);
            two.a.did("codex:1", "one", 1, "HEAD");
            match way {
                "no" => signer.says(Says::No),
                "nothing" => signer.says(Says::Nothing),
                "rubbish" => signer.says(Says::Rubbish),
                _ => signer.set("user.signingkey", &signer.at("missing")),
            }
            let ran = two.run(&two.a, &["sync", "origin", "--json"]);
            assert_eq!(ran.status, 2, "{way}: {}", ran.out);
            let one = about(&ran, "origin");
            assert_eq!(ends(&one), as_ends("no ledger", "not signed"), "{way}");
            assert_eq!((sent(&one), transcripts(&one)), ([0; 4], vec![]));
            assert_eq!((two.refs(), two.a.kept()), (vec![], vec![]), "{way}");
            assert_eq!(two.a.error(), Some("unsigned"), "{way}");
            assert!(no_directory(&two.a));
            // Git has no words for this one, so the program to look at is named.
            let names_it = text(&one, "error").contains("gpg.ssh.program");
            assert!(names_it || way != "rubbish", "{one:?}");
            // The person puts it right and runs it again.
            signer.says(Says::Yes);
            signer.set("user.signingkey", &signer.at("key"));
            let one = two.sync(&two.a, &[], 0);
            assert_eq!(
                (text(&one, "published"), two.a.error()),
                ("done".into(), None)
            );
            two.is_signed_well(&signer, &two.published()[0]);
        }
    }
}

// REQ-LEDGER-004, model: Signing.NothingUnsignedLands. The last look asks whether commits are to be signed. The other way round a
// signature that is there does no harm.
#[test]
fn signing_that_is_switched_on_meanwhile_counts() {
    for git_program in gits() {
        let (two, signer) = Two::signing("all", &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        let set = |code: &str, value: &str| git(code, &["config", "register.sign", value]);
        set(&two.a.code, "false");
        let code = two.a.code.clone();
        let mut machine = two.machine(&two.a);
        after_reading(&mut machine, 1, "/trusted", move || {
            set(&code, "true");
        });
        let one = two.sync_on(&mut machine, &[], 0);
        assert_eq!((number(&one, "tries"), signer.asked().len()), (2, 1));
        two.is_signed_well(&signer, &two.published()[0]);

        two.a.did("codex:2", "two", 1, "HEAD");
        let one = two.sync_beside(&signer, 0, |_| {
            set(&two.a.code, "false");
            Says::Yes
        });
        assert_eq!((number(&one, "tries"), signer.asked().len()), (1, 2));
        two.is_signed_well(&signer, &two.published()[0]);
    }
}

// REQ-SYNC-005, model: Signing.WhatLandsIsWhole. Nothing leads to the tree that was made for the remote, so a removal beside the key
// takes it. The run makes it again and needs no second signature.
#[test]
fn a_tree_that_a_removal_took_is_made_again() {
    for git_program in gits() {
        for is_first in [true, false] {
            let (two, signer) = Two::signing("ledger", &git_program);
            if !is_first {
                two.a.did("codex:3", "three", 1, "HEAD");
                two.sync(&two.a, &[], 0);
            }
            // No ledger that this clone ever had is the one that goes.
            two.a.did("codex:2", "two", 1, "HEAD");
            two.a.did("codex:1", "one", 1, "HEAD");
            does(&two, &two.a, &["private", "codex:2"]);
            let before = signer.asked().len();
            let one = two.sync_beside(&signer, 0, |_| {
                remove_unreachable(&two.a);
                Says::Yes
            });
            assert_eq!(
                (text(&one, "published"), number(&one, "tries")),
                ("done".into(), 2)
            );
            assert_eq!(signer.asked().len(), before + 1);
            two.remote_is_whole();
            assert_eq!(two.a.kept(), two.refs());
            assert!(!has_records_of(&two, "codex:2"));
        }
    }
}

// REQ-SYNC-005, model: Signing (WhatLandsIsWhole, TheSameIsSignedOnce). The removal comes after the key, just before the push, and
// takes the signed commit as well. The run has it still, and puts it into the store again.
#[test]
fn a_signed_commit_that_a_removal_took_is_brought_in_again() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        let store = two.a.store();
        let mut machine = two.machine(&two.a);
        on_consent(&mut machine, move |count| {
            if count == 2 {
                git(&store, &["gc", "-q", "--prune=now"]);
            }
        });
        let one = two.sync_on(&mut machine, &[], 0);
        assert_eq!((number(&one, "tries"), signer.asked().len()), (2, 1));
        two.is_signed_well(&signer, &two.published()[0]);
        two.remote_is_whole();
    }
}

// REQ-SYNC-005, model: Signing.ARunEnds. A tree that goes before every push is said in the end, whether commits are signed or not,
// and nothing is remembered about the remote.
#[test]
fn a_tree_that_always_goes_is_said() {
    for (signs, asked) in [("true", 1), ("false", 0)] {
        let (two, signer) = Two::signing("ledger", &gits()[0]);
        signer.set("register.sign", signs);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.a.did("codex:2", "two", 1, "HEAD");
        does(&two, &two.a, &["private", "codex:2"]);
        let store = two.a.store();
        let mut machine = two.machine(&two.a);
        on_consent(&mut machine, move |count| {
            if count % 2 == 0 {
                git(&store, &["gc", "-q", "--prune=now"]);
            }
        });
        let one = two.sync_on(&mut machine, &[], 2);
        assert_eq!(
            (text(&one, "published"), number(&one, "tries")),
            ("not tried".into(), 5)
        );
        assert_eq!((two.refs(), two.a.error()), (vec![], None));
        assert_eq!(signer.asked().len(), asked);
        two.sync(&two.a, &[], 0);
        two.remote_is_whole();
    }
}

// REQ-SYNC-001, REQ-PRIV-004, model: Signing.WhatWasDecidedMeanwhileCounts.
#[test]
fn what_the_user_decides_while_the_key_waits_counts() {
    for git_program in gits() {
        let decides = |arguments: &[&str]| {
            let (two, signer) = Two::signing("all", &git_program);
            two.a.did("codex:1", "one", 1, "HEAD");
            two.a.did("codex:2", "two", 1, "HEAD");
            let one = two.sync_beside(&signer, 0, |number| {
                if number == 1 {
                    does(&two, &two.a, arguments);
                }
                Says::Yes
            });
            (one, two, signer)
        };
        let (one, two, signer) = decides(&["share", "origin", "none"]);
        assert_eq!(text(&one, "published"), "not shared");
        assert_eq!((two.refs(), signer.asked().len()), (vec![], 1));

        let (one, two, signer) = decides(&["private", "codex:1"]);
        assert_eq!((sent(&one), signer.asked().len()), ([1, 1, 0, 0], 2));
        assert_eq!(held(&one), ["record private", "session private"]);
        assert!(!has_records_of(&two, "codex:1") && has_records_of(&two, "codex:2"));

        // The same commit goes, and the transcripts stay here.
        let (one, two, signer) = decides(&["share", "origin", "ledger"]);
        assert_eq!((sent(&one), transcripts(&one)), ([2, 2, 0, 0], vec![]));
        assert_eq!((two.refs().len(), signer.asked().len()), (1, 1));
        two.is_signed_well(&signer, &two.published()[0]);
    }
}

// REQ-PRIV-002, model: Signing.WhatWasPurgedMeanwhileIsNotPublished. A purge here, one that a fetch brings from another remote, and
// one that another clone publishes at this one.
#[test]
fn what_is_purged_while_the_key_waits_stays_away() {
    for git_program in gits() {
        for way in ["here", "from another remote", "at this one"] {
            let (two, signer) = Two::signing("all", &git_program);
            let before = match way {
                "at this one" => with_another_link(&two),
                _ => {
                    two.a.did("codex:1", "one", 1, "HEAD");
                    Vec::new()
                }
            };
            two.a.did("codex:2", "two", 1, "HEAD");
            let other = two.a.dir.at("other.git");
            git("/", &["init", "-q", "--bare", &other]);
            git(&two.a.code, &["remote", "add", "other", &other]);
            let purge = || match way {
                "here" => add_with_lock(&two.a, vec![tombstone("codex:1", None)]),
                "from another remote" => {
                    let record = tombstone("codex:1", None);
                    let files = [ledger_format(), file(record.path(), record.encode())];
                    let id = plant::commit_at(&other, 1, "records\n", None, &files);
                    plant::point(&other, LEDGER_REF, id.as_str());
                    does(&two, &two.a, &["fetch", "other"]);
                }
                _ => {
                    two.b.add(vec![tombstone("codex:1", None)]);
                    does(&two, &two.b, &["sync", "origin"]);
                }
            };
            let one = two.sync_beside(&signer, 0, |number| {
                if number == 1 {
                    purge();
                }
                Says::Yes
            });
            assert_eq!(
                (number(&one, "tries"), signer.asked().len()),
                (2, 2 + usize::from(!before.is_empty())),
                "{way}"
            );
            assert_eq!(records_of(&two, "codex:1"), before, "{way}");
            assert!(has_records_of(&two, "codex:2"), "{way}");
            assert_eq!(two.session_on_remote("codex:1"), None, "{way}");
            assert_eq!(two.a.error(), None);
        }
    }
}

// REQ-PRIV-002, REQ-LEDGER-005, model: Signing.WhatWasPurgedMeanwhileIsNotTakenBack. The push was taken, and before this clone notes
// it another command accepts what somebody else pushed on top of it: a purge.
#[test]
fn a_late_take_loses_no_tombstone() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        let two = Rc::new(two);
        let mut machine = two.machine(&two.a);
        let (others, mut is_done) = (Rc::clone(&two), false);
        machine.before_lock = Some(Box::new(move || {
            if !is_done && !others.refs().is_empty() {
                is_done = true;
                others.b.add(vec![tombstone("codex:1", None)]);
                does(&others, &others.b, &["sync", "origin"]);
                does(&others, &others.a, &["fetch", "origin"]);
            }
        }));
        let _ = run_on(&["sync", "origin"], &mut machine);
        assert_eq!(signer.asked().len(), 1);
        let is_kept = || {
            assert_eq!(two.a.kept(), two.refs());
            let mut all = two.records_on_remote().into_iter();
            assert!(all.any(|path| path.starts_with("tombstones/")));
            assert_eq!(two.a.ledger(), two.b.ledger());
        };
        is_kept();
        let trusted = String::from_utf8(two.a.trusted().unwrap()).unwrap();
        assert!(trusted.contains(&two.refs()[0].1), "{trusted}");
        let one = two.sync(&two.a, &[], 0);
        assert_eq!(text(&one, "published"), "nothing to send");
        is_kept();
    }
}

// REQ-NFR-004, model: Signing.NobodyIsRefusedForAKey.
#[test]
fn every_command_ends_while_a_key_waits() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        let one = two.sync_beside(&signer, 0, |number| {
            if number > 1 {
                return Says::Yes;
            }
            let start = std::time::Instant::now();
            for arguments in [
                &["status"][..],
                &["doctor"],
                &["verify"],
                &["log"],
                &["sessions"],
                &["show", "HEAD"],
                &["transcript", "codex:1"],
                &["fetch", "origin"],
                &["repair"],
                &["drain"],
                &["unlink", "HEAD", "codex:1"],
                &["link", "HEAD", "codex:1"],
                &["private", "codex:1"],
                &["allow", "codex:1"],
                &["share", "origin", "ledger"],
                &["pause"],
                &["resume"],
            ] {
                does(&two, &two.a, arguments);
            }
            // The run at work has kept its directory, though several of them put the store in order.
            assert!(!no_directory(&two.a));
            assert!(start.elapsed() < crate::PATIENCE);
            Says::Yes
        });
        assert_eq!(
            (text(&one, "published"), two.a.error()),
            ("done".into(), None)
        );
        assert!(no_directory(&two.a));
    }
}

// REQ-SYNC-005, model: Signing.OnlyTheKeysFailureIsRemembered. The directory of the run goes: nothing is known about the key then,
// whatever it said, and the run starts again.
#[test]
fn only_a_failure_to_sign_is_remembered_as_unsigned() {
    for git_program in gits() {
        for says in [Says::Yes, Says::No, Says::Nothing, Says::Rubbish] {
            let (two, signer) = Two::signing("ledger", &git_program);
            two.a.did("codex:1", "one", 1, "HEAD");
            let signing = format!("{}/signing", two.a.register());
            let one = two.sync_beside(&signer, 0, |number| {
                if number > 1 {
                    return Says::Yes;
                }
                fs::remove_dir_all(&signing).unwrap();
                says
            });
            assert_eq!(
                (number(&one, "tries"), signer.asked().len()),
                (2, 2),
                "{says:?}"
            );
            assert_eq!(two.a.error(), None);
            two.is_signed_well(&signer, &two.published()[0]);
        }
    }
}

// REQ-SYNC-005, model: Signing (OnlyTheKeysFailureIsRemembered, ARunEnds). The directory goes each time, as on a disk that is full:
// the run ends and says that, and not that somebody else changed anything.
#[test]
fn a_directory_that_always_goes_is_said() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        let signing = format!("{}/signing", two.a.register());
        let one = two.sync_beside(&signer, 2, |_| {
            fs::remove_dir_all(&signing).unwrap();
            Says::Yes
        });
        assert_eq!(
            (text(&one, "published"), number(&one, "tries")),
            ("not tried".into(), 5)
        );
        let said = text(&one, "error");
        assert!(said.contains("is gone or cannot be written"), "{said}");
        assert!(!said.contains("others changed"), "{said}");
        assert_eq!((two.refs(), two.a.error()), (vec![], None));
        two.sync(&two.a, &[], 0);
        two.is_signed_well(&signer, &two.published()[0]);
    }
}

// REQ-SYNC-005, model: Signing.OnlyTheKeysFailureIsRemembered. Another command keeps the register busy when the signed commit is to
// come into the store: the signature is lost, which is said, and it is no fault of the key.
#[test]
fn a_signature_that_a_busy_register_loses_is_said() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    two.a.did("codex:1", "one", 1, "HEAD");
    let mut machine = two.machine(&two.a);
    machine.contends = true;
    // A lock that was given back can be found busy for a moment, when another test starts a program.
    machine.instead_of_pause = Some(Box::new(|| {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }));
    let lock = two.a.layout().lock();
    let mut other = real(&two.a.code);
    let arguments = ["sync", "origin", "--json"];
    let ran = signer.run_beside(&mut machine, &arguments, |_| {
        crate::take(&mut other, &lock);
        Says::Yes
    });
    other.unlock(&lock).unwrap();
    assert_eq!(ran.status, 2, "{}", ran.out);
    let one = about(&ran, "origin");
    assert!(text(&one, "error").contains("the signature is lost"));
    assert_eq!((two.refs(), two.a.error()), (vec![], None));
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(
        (text(&one, "published"), signer.asked().len()),
        ("done".into(), 2)
    );
}

// REQ-SYNC-005, model: Signing.ANoIsHeeded.
#[test]
fn a_no_ends_the_run_also_when_the_ledger_moved() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.b.did("codex:3", "three", 1, "HEAD");
        let one = two.sync_beside(&signer, 2, |_| {
            two.a.did("codex:2", "two", 1, "HEAD");
            does(&two, &two.b, &["sync", "origin"]);
            Says::No
        });
        assert_eq!(
            (text(&one, "published"), number(&one, "tries")),
            ("not signed".into(), 1)
        );
        assert_eq!((signer.asked().len(), two.a.error()), (1, Some("unsigned")));
        assert!(!has_records_of(&two, "codex:1") && has_records_of(&two, "codex:3"));
    }
}

// REQ-PRIV-002, model: Signing.ARemovalIsNotDenied. A removal asks whether anything is left in the store that it took out, and has the
// lock until it knows. A signature that is made at that moment writes nothing there.
#[test]
fn a_purge_finishes_while_a_key_waits() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.a.did("codex:2", "zorblax", 1, "HEAD");
        does(&two, &two.a, &["private", "codex:2"]);
        let (code, store, lock) = (&two.a.code, two.a.store(), two.a.layout().lock());
        let everything = |store: &str| {
            let all = [
                "cat-file",
                "--batch-all-objects",
                "--batch-check=%(objectname)",
            ];
            let all = git(store, &all);
            all.lines().map(String::from).collect::<BTreeSet<String>>()
        };
        let reachable = |store: &str| {
            let all = ["rev-list", "--objects", "--no-object-names", "--all"];
            let all = git(store, &all);
            all.lines().map(String::from).collect::<BTreeSet<String>>()
        };
        let machine = Counted::new(&two.a, &two.git).host();
        let one = signer.run_beside(machine, &["sync", "origin", "--json"], |number| {
            if number > 1 {
                return Says::Yes;
            }
            let name = session_name("codex:2");
            let mut purge = two.machine(&two.a);
            let is_signed = Rc::new(std::cell::Cell::new(false));
            let (signed, of_store) = (is_signed.clone(), store.to_string());
            let (code, register) = (code.clone(), two.a.register());
            let (answers, held) = (signer.answers(), lock.clone());
            purge.before_each = Some(Box::new(move || {
                let has_ref = || !git(&of_store, &["for-each-ref", &name]).is_empty();
                if signed.get() || has_ref() {
                    return;
                }
                signed.set(true);
                // The refs are gone, and the purge has the lock until it knows that the objects are too.
                assert_eq!(real(&code).try_lock(&held), Ok(register_host::Locked::Busy));
                answers(1, Says::Yes);
                // The run has its commit, and waits for the lock to bring it in. Until then its directory says that it waits.
                let sign = format!("{held}.wait");
                crate::install::drained::wait_until("the signature", || {
                    real(&code).probe_lock(&sign) == Ok(Some(register_host::Locked::Busy))
                });
                let mut signing = fs::read_dir(format!("{register}/signing")).unwrap();
                assert!(signing.next().is_some());
            }));
            let ran = run_on(&["purge", "codex:2", "--json"], &mut purge);
            drop(purge);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
            assert!(is_signed.get(), "the test did not come in between");
            Says::Yes
        });
        assert_eq!((one.status, one.err.as_str()), (0, ""), "{}", one.out);
        // The ledger of this clone moved, and what the remote may have did not, so the signature serves.
        assert_eq!(signer.asked().len(), 1);
        two.remote_is_whole();
        assert!(!has_records_of(&two, "codex:2") && has_records_of(&two, "codex:1"));
        // The next removal finds nothing that only the signed commit led to.
        does(&two, &two.a, &["purge", "codex:2"]);
        assert_eq!(everything(&store), reachable(&store));
    }
}

// REQ-SYNC-005, model: Signing.TheSameIsSignedOnce. What came to the ledger meanwhile is not for the remote, so the run starts again
// and comes to the same commit.
#[test]
fn the_same_commit_is_signed_once() {
    for git_program in gits() {
        let (two, signer) = Two::signing("all", &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        let one = two.sync_beside(&signer, 0, |_| {
            two.a.did("codex:2", "two", 1, "HEAD");
            does(&two, &two.a, &["private", "codex:2"]);
            Says::Yes
        });
        assert_eq!((number(&one, "tries"), signer.asked().len()), (2, 1));
        assert_eq!((sent(&one), transcripts(&one).len()), ([1, 1, 0, 0], 1));
        two.is_signed_well(&signer, &two.published()[0]);
        assert!(!has_records_of(&two, "codex:2"));
    }
}

// REQ-SYNC-004, model: Signing.ARunEnds. Somebody else is faster each time.
#[test]
fn a_run_asks_the_key_five_times_at_most() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    two.a.did("codex:1", "one", 1, "HEAD");
    let (mut last, mut records) = (None, Vec::new());
    let one = two.sync_beside(&signer, 2, |number| {
        records.push(link(number as u64, 9, 0));
        last = Some(two.plant(last.as_ref(), &records));
        Says::Yes
    });
    assert_eq!(
        (text(&one, "published"), number(&one, "tries")),
        ("kept moving".into(), 5)
    );
    assert_eq!((signer.asked().len(), two.a.error()), (5, None));
    assert!(!has_records_of(&two, "codex:1"));
}

// REQ-STORE-007, model: Signing.NothingStaysOfAKilledRun. The program is killed while its key waits. Its directory is counted and
// goes with the next write, though the Git that was started still waits. That of a run at work is neither counted nor removed.
#[test]
fn the_directory_of_a_killed_run_goes() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        signer.waits();
        let bin = git_program.parent().unwrap().display();
        let mut environment = plain_env(crate::home_of(&two.a.code).as_ref());
        environment.retain(|(name, _)| name != "PATH");
        let path = format!("{bin}:{}", std::env::var("PATH").unwrap());
        let mut command = Command::new(PROGRAM);
        command
            .args(["sync", "origin"])
            .current_dir(&two.a.code)
            .env_clear()
            .envs(environment)
            .env("PATH", path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut running = Running::start(&mut command);
        signer.wait_for(1);
        let says = |what: &str| {
            let ran = run_on(&["doctor"], Counted::new(&two.a, &two.git).host());
            let line = ran
                .out
                .lines()
                .find(|line| line.contains("leftovers"))
                .unwrap();
            assert!(line.contains(what), "{line}");
        };
        says("none");
        does(&two, &two.a, &["repair"]);
        assert!(!no_directory(&two.a));

        running.kill().unwrap();
        running.wait().unwrap();
        says("1 unfinished signature");
        two.a.did("codex:2", "two", 1, "HEAD");
        assert!(no_directory(&two.a));
        signer.answer(1, Says::Yes);
        let one = two.sync_beside(&signer, 0, |_| Says::Yes);
        assert_eq!(sent(&one), [2, 2, 0, 0]);
        assert!(two.published().len() == 1 && no_directory(&two.a));
    }
}
