//! A purge when the ledger commits that this clone publishes are to be signed (ARCHITECTURE section 5.5, "Signing", and section
//! 5.6; DECISIONS D57 and D99). Its tombstone reaches a remote signed or not at all, and the transcripts go from there in any case.

use std::process::Stdio;
use std::time::Duration;

use register_kernel::names::LEDGER_REF;

use super::*;
use crate::binary::PROGRAM;
use crate::install::drained::wait_until;
use crate::plant::{self, file, ledger_format};
use crate::processes::Counted;
use crate::recorded::tombstone;
use crate::running::Running;
use crate::support::plain_env;
use crate::sync::session_name;
use crate::sync::signing::signer::{Says, Signer, no_directory};

const DELETED: &str = "The transcripts of the session are deleted there all the same.";

/// The two clones and the remote with the session, and the key of the user of the first clone, who signs from now on.
fn signing(git: std::path::PathBuf) -> (Two, Signer) {
    let two = Two::with_session("all", git);
    let signer = Signer::of(&two.a);
    (two, signer)
}

impl Two {
    /// Runs `purge` for the session of the tests in the first clone beside something else, and gives the document.
    #[track_caller]
    fn purge_beside(
        &self,
        signer: &Signer,
        status: u8,
        meanwhile: impl FnMut(usize) -> Says + Send,
    ) -> Json {
        let mut machine = self.machine(&self.a);
        let ran = signer.run_beside(&mut machine, &["purge", SESSION, "--json"], meanwhile);
        assert_eq!(ran.status, status, "{} {}", ran.out, ran.err);
        of(&ran, SESSION)
    }

    /// Whether the tombstone is on the remote, in a signed commit, and nothing else is of the session, here either.
    #[track_caller]
    fn is_purged_and_signed(&self, signer: &Signer) {
        assert_eq!((self.tombstones().len(), self.has_marker()), (1, false));
        assert_eq!(self.session_on_remote(SESSION), None);
        self.is_signed_well(signer, &self.published()[0]);
        self.remote_is_whole();
        assert_eq!((self.a.waits(SESSION), self.a.error()), (vec![], None));
        assert!(!self.a.holds(MARKER) && no_directory(&self.a));
    }
}

/// Runs a command in the first clone, which has to do what it was asked for.
#[track_caller]
fn does(two: &Two, arguments: &[&str]) {
    let ran = run_on(arguments, Counted::new(&two.a, &two.git).host());
    assert_eq!(ran.status, 0, "{arguments:?}: {} {}", ran.out, ran.err);
}

fn error_of(document: &Json) -> String {
    text(&list(document, "remotes")[0], "error")
}

// REQ-LEDGER-004, REQ-PRIV-002, model: Signing.NothingUnsignedLands. The commit with the tombstone is signed as every other one that is
// published, and the key is shown nothing of the session.
#[test]
fn the_tombstone_is_published_in_a_signed_commit() {
    for git_program in gits() {
        for format in ["sha1", "sha256"] {
            let two = Two::of(format, git_program.clone());
            for one in [&two.a, &two.b] {
                one.ok(&["share", "origin", "all"]);
            }
            two.a.did(SESSION, MARKER, 1, "HEAD");
            two.a.did("codex:7", "stays", 1, "HEAD");
            two.sync(&two.a, &[], 0);
            two.sync(&two.b, &[], 0);
            let signer = Signer::of(&two.a);
            let done = two.purge(&two.a, 0);
            assert_eq!(results(&done), ended("origin", "done"));
            let [asked] = &signer.asked()[..] else {
                panic!("{format}: {:?}", signer.asked())
            };
            assert!(!asked.contains(MARKER) && !asked.contains(SESSION));
            two.is_purged_and_signed(&signer);
            assert_eq!(two.a.kept(), two.refs());
            assert!(two.session_on_remote("codex:7").is_some());
            // The other clone takes it, and nobody has anything to sign any more.
            two.sync(&two.b, &[], 0);
            assert!(!two.b.holds(MARKER));
            two.purge(&two.a, 0);
            two.sync(&two.a, &[], 0);
            assert_eq!(signer.asked().len(), 1);
        }
    }
}

// REQ-LEDGER-004, model: Signing.NothingUnsignedLands. The last look of a deletion asks whether commits are to be signed now. The other
// way round a signature that is there does no harm.
#[test]
fn signing_that_is_switched_on_during_a_purge_counts() {
    for git_program in gits() {
        for is_ordered in [true, false] {
            let (two, signer) = signing(git_program.clone());
            let set = |code: &str, value: &str| git(code, &["config", "register.sign", value]);
            set(&two.a.code, "false");
            if !is_ordered {
                tombstone_from_elsewhere(&two);
            }
            // The tombstone in the store is the first thing that is written, when the purge is of this clone. The commit for the
            // remote is made after the settings were read.
            let (code, mut writes) = (two.a.code.clone(), usize::from(!is_ordered));
            let mut machine = two.machine(&two.a);
            machine.meanwhile = Some(Box::new(move || {
                writes += 1;
                if writes == 2 {
                    set(&code, "true");
                }
            }));
            let arguments: &[&str] = match is_ordered {
                true => &["purge", SESSION],
                false => &["sync", "origin"],
            };
            let ran = run_on(arguments, &mut machine);
            assert_eq!(ran.status, 0, "{}", ran.err);
            drop(machine);
            assert_eq!(signer.asked().len(), 1);
            two.is_purged_and_signed(&signer);
        }

        let (two, signer) = signing(git_program);
        two.purge_beside(&signer, 0, |_| {
            git(&two.a.code, &["config", "register.sign", "false"]);
            Says::Yes
        });
        assert_eq!(signer.asked().len(), 1);
        two.is_purged_and_signed(&signer);
    }
}

/// Brings a tombstone of the session into the first clone from a remote that nobody shares with.
fn tombstone_from_elsewhere(two: &Two) {
    let other = two.a.dir.at("other.git");
    git("/", &["init", "-q", "--bare", &other]);
    git(&two.a.code, &["remote", "add", "other", &other]);
    let record = tombstone(SESSION, None);
    let files = [ledger_format(), file(record.path(), record.encode())];
    let id = plant::commit_at(&other, 1, "records\n", None, &files);
    plant::point(&other, LEDGER_REF, id.as_str());
    let ran = two.run(&two.a, &["fetch", "other"]);
    assert_eq!(ran.status, 0, "{} {}", ran.out, ran.err);
}

// REQ-PRIV-002, REQ-LEDGER-004, DECISIONS D57 point 3, model: Signing (NothingUnsignedLands, ANoIsHeeded). The key gives nothing: the
// tombstone does not go, the transcripts go, and it is remembered and said. The next `sync` finishes it.
#[test]
fn without_a_signature_the_transcripts_go_and_the_tombstone_waits() {
    for git_program in gits() {
        for says in [Says::No, Says::Nothing, Says::Rubbish] {
            let (two, signer) = signing(git_program.clone());
            signer.says(says);
            let done = two.purge(&two.a, 2);
            assert_eq!(results(&done), ended("origin", "not signed"), "{says:?}");
            let error = error_of(&done);
            assert!(error.contains("has to be signed and was not"), "{error}");
            assert!(error.ends_with(DELETED), "{error}");
            let here = done.get("here").unwrap();
            assert!(is(here, "isRemoved"));
            assert_eq!(two.session_on_remote(SESSION), None);
            assert_eq!((two.tombstones(), two.has_marker()), (vec![], false));
            assert_eq!(two.a.waits(SESSION), waiting("origin", "not signed"));
            assert_eq!(two.a.error(), Some("unsigned"));
            assert!(!two.a.holds(MARKER) && no_directory(&two.a));
            assert_eq!(signer.asked().len(), 1);
            let row = "1 session not deleted on every remote yet: 'gitregister sync' tries again";
            assert!(two.a.ok(&["status"]).contains(row));

            signer.says(Says::Yes);
            two.sync(&two.a, &[], 0);
            assert_eq!(signer.asked().len(), 2);
            two.is_purged_and_signed(&signer);
        }
    }
}

// REQ-LEDGER-004, model: Signing.ANoIsHeeded. The key is not asked again by the same command: not when the transcripts moved before
// their deletion, not for another session, and not for what else a `sync` has for that remote.
#[test]
fn a_command_that_heard_no_does_not_ask_again() {
    for git_program in gits() {
        let (two, signer) = signing(git_program);
        let done = two.purge_beside(&signer, 2, |_| {
            two.b.did(SESSION, &format!("{MARKER} again"), 5, "HEAD");
            two.sync(&two.b, &[], 0);
            Says::No
        });
        assert_eq!(results(&done), ended("origin", "not signed"));
        assert_eq!((two.has_marker(), signer.asked().len()), (false, 1));

        // There is another purge that waits, and something new for the remote.
        signer.says(Says::No);
        two.a.ok(&["share", "origin", "none"]);
        purge_on(&mut two.machine(&two.a), "codex:7", 2);
        two.a.ok(&["share", "origin", "all"]);
        two.a.did("codex:9", "new", 1, "HEAD");
        assert_eq!(signer.asked().len(), 2);
        let ran = two.run(&two.a, &["sync", "origin", "--json"]);
        assert_eq!((ran.status, signer.asked().len()), (2, 3), "{}", ran.out);
        let one = about(&ran, "origin");
        assert_eq!(text(&one, "published"), "not signed");
        for session in [SESSION, "codex:7"] {
            assert_eq!(two.a.waits(session), waiting("origin", "not signed"));
        }
        assert_eq!(
            (two.a.error(), two.tombstones()),
            (Some("unsigned"), vec![])
        );

        signer.says(Says::Yes);
        two.sync(&two.a, &[], 0);
        assert_eq!((two.tombstones().len(), two.a.error()), (2, None));
        two.is_signed_well(&signer, &two.published()[0]);
        assert!(two.session_on_remote("codex:9").is_some());
        for session in [SESSION, "codex:7"] {
            assert_eq!(two.a.waits(session), vec![]);
        }
    }
}

// REQ-PRIV-002, REQ-LEDGER-004: the deletion itself fails after a key that said no. What it ended with is said, and the failure of the
// key is remembered, so that nothing automatic asks for it.
#[test]
fn a_failure_of_the_key_is_remembered_whatever_comes_after_it() {
    for git_program in gits() {
        let (two, signer) = signing(git_program);
        signer.says(Says::No);
        let mut machine = two.machine(&two.a);
        // The only push is the one of the deletion. Nobody hears its answer, nor how the remote is after it.
        machine.loses = Some((" push ", 0, crate::disturbed::Lost::Away));
        let done = purge_on(&mut machine, SESSION, 2);
        drop(machine);
        assert_eq!(results(&done), ended("origin", "unreachable"));
        assert_eq!(two.a.error(), Some("unsigned"));
        assert_eq!(two.a.waits(SESSION), waiting("origin", "unreachable"));
    }
}

// REQ-PRIV-002, REQ-SYNC-005, model: Signing (OnlyTheKeysFailureIsRemembered, ARunEnds). The directory of the run goes: nothing is known
// about the key then, and the purge starts again. When it goes each time, that is said, nothing is remembered about the remote, and
// the next `sync` finishes the deletion.
#[test]
fn a_purge_whose_directory_goes_starts_again() {
    for git_program in gits() {
        for goes_always in [false, true] {
            let (two, signer) = signing(git_program.clone());
            let directory = format!("{}/signing", two.a.register());
            let done = two.purge_beside(&signer, if goes_always { 2 } else { 0 }, |number| {
                if number == 1 || goes_always {
                    fs::remove_dir_all(&directory).unwrap();
                }
                Says::Yes
            });
            assert_eq!(signer.asked().len(), if goes_always { 5 } else { 2 });
            if goes_always {
                assert_eq!(results(&done), ended("origin", "unreachable"));
                let error = error_of(&done);
                assert!(error.contains("is gone or cannot be written"), "{error}");
                assert_eq!((two.tombstones(), two.a.error()), (vec![], None));
                assert_eq!(two.a.waits(SESSION), waiting("origin", "unreachable"));
                two.sync(&two.a, &[], 0);
            }
            two.is_purged_and_signed(&signer);
        }
    }
}

// REQ-LEDGER-004, REQ-NFR-004: whoever purges is told that the key waits, as with `sync`.
#[test]
fn a_person_is_told_while_the_key_of_a_purge_waits() {
    for git_program in gits() {
        let (two, signer) = signing(git_program);
        let host = Counted::new(&two.a, &two.git).host();
        let mut machine = Disturbed::on(host.with_patience(Duration::ZERO));
        let said = machine.said.clone();
        let line = "gitregister: origin: waiting for your key to sign the ledger commit\n";
        let ran = signer.run_beside(&mut machine, &["purge", SESSION, "--json"], |_| {
            wait_until("the line", || said.text().len() >= line.len());
            Says::Yes
        });
        of(&ran, SESSION);
        assert_eq!((ran.status, said.text().as_str()), (0, line));
        two.is_purged_and_signed(&signer);
    }
}

// REQ-PRIV-002, REQ-LEDGER-004: a value that is neither true nor false is never taken for "no". It keeps the tombstone here and not the
// transcripts there, whether the purge is of this clone or of somebody else.
#[test]
fn a_setting_that_cannot_be_read_keeps_only_the_tombstone() {
    for git_program in gits() {
        for is_ordered in [true, false] {
            let (two, signer) = signing(git_program.clone());
            if !is_ordered {
                tombstone_from_elsewhere(&two);
            }
            signer.set("register.sign", "perhaps");
            if is_ordered {
                let done = two.purge(&two.a, 2);
                assert_eq!(results(&done), ended("origin", "not signed"));
                let error = error_of(&done);
                assert!(error.contains("register.sign") && error.ends_with(DELETED));
            } else {
                let ran = two.run(&two.a, &["sync", "origin"]);
                assert_eq!(ran.status, 2);
                let row = "  deletion of codex:1: not signed\n";
                assert!(ran.out.contains(row), "{}", ran.out);
            }
            assert_eq!((two.tombstones(), two.has_marker()), (vec![], false));
            assert_eq!(two.a.waits(SESSION), waiting("origin", "not signed"));
            // It is the configuration of this clone, and no fault of the remote or of the key.
            assert_eq!((two.a.error(), signer.asked().len()), (None, 0));
            signer.unset("register.sign");
            two.sync(&two.a, &[], 0);
            two.is_purged_and_signed(&signer);
        }
    }
}

// REQ-PRIV-002: a deletion of which only the transcripts are left publishes no ledger, so no key and no setting matters.
#[test]
fn transcripts_alone_go_without_a_key() {
    for git_program in gits() {
        for sign in ["true", "perhaps"] {
            let two = Two::with_session("all", git_program.clone());
            let script = "case \"$1\" in refs/register/sessions/*) exit 1;; esac";
            two.hook("update", script);
            two.purge(&two.a, 2);
            assert_eq!((two.tombstones().len(), two.has_marker()), (1, true));
            fs::remove_file(format!("{}/hooks/update", two.remote)).unwrap();
            let signer = Signer::of(&two.a);
            signer.says(Says::No);
            signer.set("register.sign", sign);
            assert_eq!(results(&two.purge(&two.a, 0)), ended("origin", "done"));
            assert_eq!((two.has_marker(), signer.asked().len()), (false, 0));
        }
    }
}

// REQ-PRIV-002, REQ-LEDGER-004: a tombstone of somebody else, with the consent of this clone, goes the same way.
#[test]
fn a_deletion_with_consent_goes_without_a_signature_too() {
    for git_program in gits() {
        let (two, signer) = signing(git_program);
        tombstone_from_elsewhere(&two);
        signer.says(Says::No);
        let ran = two.run(&two.a, &["sync", "origin"]);
        assert_eq!((ran.status, signer.asked().len()), (2, 1), "{}", ran.out);
        assert!(ran.out.contains("  deletion of codex:1: not signed\n"));
        assert_eq!((two.tombstones(), two.has_marker()), (vec![], false));
        assert_eq!(two.a.error(), Some("unsigned"));
        signer.says(Says::Yes);
        two.sync(&two.a, &[], 0);
        two.is_purged_and_signed(&signer);
    }
}

// REQ-PRIV-002, model: Signing (WhatWasPurgedMeanwhileIsNotPublished, NobodyIsRefusedForAKey). A `sync` waits for its key with a tree
// that links the session, while a purge of the same clone takes the session away here and there, with a signature of its own. What
// the `sync` got signed never lands, and nothing of the session comes back.
#[test]
fn a_purge_beside_a_sync_that_waits_for_its_key() {
    for git_program in gits() {
        // A purge of what the remote does not know asks no key.
        for (is_there, signs_purge) in [
            (true, Some(Says::Yes)),
            (true, Some(Says::No)),
            (false, None),
        ] {
            let (two, signer) = match is_there {
                true => signing(git_program.clone()),
                false => {
                    let two = Two::sharing("all", git_program.clone());
                    two.a.did(SESSION, MARKER, 1, "HEAD");
                    let signer = Signer::of(&two.a);
                    (two, signer)
                }
            };
            two.a
                .did(SESSION, &format!("{MARKER} once more"), 3, "HEAD");
            two.a.did("codex:9", "new", 1, "HEAD");
            let is_no = signs_purge == Some(Says::No);
            two.sync_beside(&signer, 0, |number| {
                if number == 1 {
                    if let Some(says) = signs_purge {
                        signer.answer(2, says);
                    }
                    two.purge(&two.a, if is_no { 2 } else { 0 });
                    // That of the `sync`, which is at work.
                    assert!(!no_directory(&two.a));
                    assert!(!two.a.holds(MARKER) && !two.has_marker());
                    assert_eq!(two.a.error(), is_no.then_some("unsigned"));
                }
                Says::Yes
            });
            assert!(!two.a.holds(MARKER) && !two.has_marker());
            assert!(two.session_on_remote("codex:9").is_some());
            assert_eq!((two.a.waits(SESSION), two.a.error()), (vec![], None));
            // Of the transcript that only the other clone captured nothing is asked for.
            let mut there = two.refs();
            there.retain(|(name, _)| *name != session_name("codex:6"));
            assert_eq!(two.a.kept(), there);
            assert_eq!(two.tombstones().len(), usize::from(is_there));
            two.is_signed_well(&signer, &two.published()[0]);
            two.remote_is_whole();
            assert!(no_directory(&two.a));
            // The commit that nobody published came into the store without its tree, which the purge had taken. It is in
            // nobody's way, and goes with the next removal.
            let signed = || {
                let all = [
                    "--batch-all-objects",
                    "--batch-check=%(objecttype) %(objectname)",
                ];
                let all = git(two.a.store(), &[&["cat-file"][..], &all].concat());
                let commits = all.lines().filter_map(|line| line.strip_prefix("commit "));
                let text = |id| git(two.a.store(), &["cat-file", "commit", id]);
                commits.filter(|id| text(id).contains("gpgsig")).count()
            };
            let before = signed();
            does(&two, &["repair"]);
            does(&two, &["purge", SESSION]);
            let after = signed();
            assert_eq!(
                (before - after, after),
                (1, usize::from(is_there && !is_no) + 1)
            );
            git(two.a.store(), &["fsck", "--strict", "--no-dangling"]);
        }
    }
}

// REQ-PRIV-002, model: Signing (WhatLandsIsWhole, TheSameIsSignedOnce). A second purge beside the key of the first takes the tree that
// the first is to publish. The first makes it again, and its signature serves.
#[test]
fn a_purge_beside_the_key_of_another_purge() {
    for git_program in gits() {
        let (two, signer) = signing(git_program);
        two.a.did("codex:9", "quagga", 1, "HEAD");
        let done = two.purge_beside(&signer, 0, |_| {
            // No remote has it, so no key is asked.
            does(&two, &["purge", "codex:9"]);
            assert!(!two.a.holds("quagga"));
            Says::Yes
        });
        assert_eq!(results(&done), ended("origin", "done"));
        assert_eq!(signer.asked().len(), 1);
        two.is_purged_and_signed(&signer);
        assert!(!two.a.holds("quagga"));
        git(two.a.store(), &["fsck", "--strict", "--no-dangling"]);
    }
}

// REQ-STORE-007, REQ-PRIV-002, model: Signing.NothingStaysOfAKilledRun. A `sync` was killed while its key waited, and the next command
// is a purge, which takes its directory away and ends as ever.
#[test]
fn a_purge_takes_the_directory_of_a_killed_run() {
    for git_program in gits() {
        let (two, signer) = signing(git_program.clone());
        two.a.did("codex:9", "new", 1, "HEAD");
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
        running.kill().unwrap();
        running.wait().unwrap();
        assert!(!no_directory(&two.a));
        signer.answer(2, Says::Yes);
        assert_eq!(results(&two.purge(&two.a, 0)), ended("origin", "done"));
        two.is_purged_and_signed(&signer);
        signer.answer(1, Says::Yes);
        signer.answer(3, Says::Yes);
        does(&two, &["sync", "origin"]);
        assert!(two.session_on_remote("codex:9").is_some());
        two.is_purged_and_signed(&signer);
    }
}
