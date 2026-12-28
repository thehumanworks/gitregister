//! `--restore` where somebody made a new start, when commits are to be signed: the commit that joins the two histories is signed as any
//! other that is published, and has both as its parents (ARCHITECTURE section 5.5; DECISIONS D78 point 2, D99).

use super::super::history::mirror;
use super::*;

/// What `verify --require-signed` finds in a clone, and its status.
fn verified(two: &Two, of: &Fixture) -> (u8, Json) {
    let ran = two.run(of, &["verify", "--require-signed", "--full", "--json"]);
    (ran.status, ran.json().get("signatures").unwrap().clone())
}

/// Lets the second clone sign with the key of the first, and both accept it.
fn both_sign(two: &Two, signer: &Signer) {
    for name in [
        "gpg.format",
        "user.signingkey",
        "gpg.ssh.program",
        "commit.gpgsign",
    ] {
        let config = two.a.dir.at("home/.gitconfig");
        let value = git("/", &["config", "--file", &config, name]);
        git(&two.b.code, &["config", name, value.trim_end()]);
    }
    for one in [&two.a, &two.b] {
        let allowed = signer.at("allowed");
        git(
            &one.code,
            &["config", "gpg.ssh.allowedSignersFile", &allowed],
        );
    }
}

/// The remote lost its ledger, and the second clone, which had accepted less, put that back and went on from there. Gives the ledger
/// that the remote has now, and the one that the first clone accepted last.
fn apart(two: &Two) -> [String; 2] {
    two.b.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.b, &[], 0);
    two.sync(&two.a, &[], 0);
    two.a.did("codex:2", "two", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    let last = two.published()[0].clone();
    mirror(two);
    two.sync(&two.b, &["--restore"], 0);
    two.b.did("codex:3", "three", 1, "HEAD");
    two.sync(&two.b, &[], 0);
    [two.published()[0].clone(), last]
}

fn parents(two: &Two, commit: &str) -> Vec<String> {
    let line = git(&two.remote, &["rev-list", "--parents", "-1", commit]);
    let parents = line.split_whitespace().skip(1);
    parents.map(str::to_string).collect()
}

fn restore_beside(
    two: &Two,
    signer: &Signer,
    status: u8,
    meanwhile: impl FnMut(usize) -> Says + Send,
) -> Json {
    let arguments = ["sync", "origin", "--json", "--restore"];
    let ran = signer.run_beside(&mut two.machine(&two.a), &arguments, meanwhile);
    assert_eq!(ran.status, status, "{} {}", ran.out, ran.err);
    about(&ran, "origin")
}

// REQ-LEDGER-004, REQ-LEDGER-005, model: Signing.NothingUnsignedLands. One signature for the join, which keeps both parents, and then
// every clone goes on from it and finds every published commit signed.
#[test]
fn a_join_is_signed_and_keeps_both_parents() {
    for git_program in gits() {
        for format in ["sha1", "sha256"] {
            let two = Two::of(format, git_program.clone());
            for one in [&two.a, &two.b] {
                one.ok(&["share", "origin", "all"]);
            }
            let signer = Signer::of(&two.a);
            both_sign(&two, &signer);
            let both = apart(&two);
            let before = signer.asked().len();
            let dry = two.sync(&two.a, &["--restore", "--dry-run"], 0);
            assert_eq!(signer.asked().len(), before);
            let one = two.sync(&two.a, &["--restore"], 0);
            assert_eq!(dry.get("records"), one.get("records"));
            assert_eq!(one.get("isRestoredUnsigned"), None);
            assert_eq!(signer.asked().len(), before + 1);
            let join = two.published()[0].clone();
            assert_eq!(parents(&two, &join), both);
            two.is_signed_well(&signer, &join);
            two.remote_is_whole();
            assert!(two.a.error().is_none() && no_directory(&two.a));

            for one in [&two.b, &two.a] {
                assert_eq!(sent(&two.sync(one, &[], 0)), [0; 4]);
                let (status, found) = verified(&two, one);
                assert_eq!(status, 0, "{found:?}");
                let all = two.published().len() as u64;
                assert_eq!((number(&found, "accepted"), all), (all, 4));
            }
            assert_eq!(two.a.ledger(), two.b.ledger());
            // What is published after it is signed on top of it.
            two.b.did("codex:4", "four", 1, "HEAD");
            two.sync(&two.b, &[], 0);
            assert_eq!(parents(&two, LEDGER_REF), [join]);
            two.sync(&two.a, &[], 0);
            assert_eq!(verified(&two, &two.a).0, 0);
        }
    }
}

// REQ-LEDGER-004, model: Signing (NothingUnsignedLands, ANoIsHeeded). Without a signature the remote stays as it is, and why is
// remembered.
#[test]
fn a_join_without_a_signature_does_not_go() {
    for git_program in gits() {
        for says in [Says::No, Says::Nothing, Says::Rubbish] {
            let (two, signer) = Two::signing("all", &git_program);
            apart(&two);
            let before = (two.refs(), two.a.ledger(), two.a.trusted());
            let asked = signer.asked().len();
            let one = restore_beside(&two, &signer, 2, |_| says);
            assert_eq!(text(&one, "published"), "not signed", "{says:?}");
            assert!(text(&one, "error").contains("sync --restore origin' again"));
            assert_eq!((sent(&one), transcripts(&one)), ([0; 4], vec![]));
            assert_eq!((two.refs(), two.a.ledger(), two.a.trusted()), before);
            assert_eq!(two.a.error(), Some("unsigned"), "{says:?}");
            assert_eq!(signer.asked().len(), asked + 1);
            assert!(no_directory(&two.a));
            two.sync(&two.a, &["--restore"], 0);
            assert_eq!((two.published().len(), two.a.error()), (4, None));
        }
    }
}

// REQ-SYNC-005, model: Signing (WhatLandsIsWhole, TheSameIsSignedOnce, OnlyTheKeysFailureIsRemembered). What others do while the key
// waits for the join: it goes whole, the same one is signed once, and one that would be another is signed again.
#[test]
fn a_join_whose_key_waits_starts_again_from_what_is_there() {
    for git_program in gits() {
        for (way, signatures) in [
            ("removal", 1),
            ("capture", 1),
            ("no directory", 2),
            ("push", 2),
        ] {
            let (two, signer) = Two::signing("ledger", &git_program);
            let [_, last] = apart(&two);
            let asked = signer.asked().len();
            two.a.did("codex:6", "six", 1, "HEAD");
            two.a.ok(&["private", "codex:6"]);
            restore_beside(&two, &signer, 0, |number| {
                match way {
                    _ if number > 1 => {}
                    "removal" => remove_unreachable(&two.a),
                    "capture" => {
                        two.a.did("codex:7", "seven", 1, "HEAD");
                        does(&two, &two.a, &["private", "codex:7"]);
                    }
                    "no directory" => {
                        fs::remove_dir_all(format!("{}/signing", two.a.register())).unwrap();
                    }
                    _ => {
                        two.b.did("codex:8", "eight", 1, "HEAD");
                        does(&two, &two.b, &["sync", "origin"]);
                    }
                }
                Says::Yes
            });
            assert_eq!(signer.asked().len(), asked + signatures, "{way}");
            let join = two.published()[0].clone();
            assert_eq!(parents(&two, &join)[1], last, "{way}");
            two.is_signed_well(&signer, &join);
            two.remote_is_whole();
            let there = two.records_on_remote().len();
            assert_eq!(there, 6 + 2 * usize::from(way == "push"), "{way}");
            assert!(!has_records_of(&two, "codex:6") && !has_records_of(&two, "codex:7"));
            assert!(two.a.error().is_none() && no_directory(&two.a), "{way}");
        }
    }
}

// REQ-SYNC-001, REQ-PRIV-004, model: Signing.WhatWasDecidedMeanwhileCounts.
#[test]
fn what_the_user_decides_while_the_key_of_a_join_waits_counts() {
    for git_program in gits() {
        for decision in [&["private", "codex:2"][..], &["share", "origin", "none"]] {
            let (two, signer) = Two::signing("all", &git_program);
            let [there, _] = apart(&two);
            let one = restore_beside(&two, &signer, 2, |_| {
                does(&two, &two.a, decision);
                Says::Yes
            });
            assert_eq!(two.published()[0], there, "{decision:?}");
            assert_eq!((sent(&one), transcripts(&one)), ([0; 4], vec![]));
            assert!(!has_records_of(&two, "codex:2"));
        }
    }
}

// REQ-LEDGER-004: what goes back below the join has no signature, though commits are to be signed. The output says so before and
// after, and `verify` names those commits and not the join.
#[test]
fn a_join_with_what_has_no_signature_says_so() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        both_sign(&two, &signer);
        for one in [&two.a, &two.b] {
            git(&one.code, &["config", "register.sign", "false"]);
        }
        apart(&two);
        let restored = |more: &[&str]| {
            let arguments = ["sync", "origin", "--restore", "--json"];
            let ran = two.run(&two.a, &[&arguments, more].concat());
            assert_eq!(ran.status, 0, "{}", ran.err);
            let said = ran.err.contains("is joined") && ran.err.contains("has no signature");
            let marked = about(&ran, "origin").get("isRestoredUnsigned").is_some();
            assert_eq!(said, marked, "{}", ran.err);
            said
        };
        assert!(!restored(&["--dry-run"]));
        git(&two.a.code, &["config", "register.sign", "true"]);
        assert!(restored(&["--dry-run"]) && restored(&[]));
        let join = two.published()[0].clone();
        two.is_signed_well(&signer, &join);
        let (status, found) = verified(&two, &two.a);
        assert_eq!((status, number(&found, "accepted")), (1, 1));
        assert_eq!(number(&found, "unsigned"), 3);
        // The join has all of them before it.
        let key = "register.origin.signedFrom";
        git(&two.a.code, &["config", "--local", key, &join]);
        let (status, found) = verified(&two, &two.a);
        assert_eq!((status, number(&found, "leftOut")), (0, 4));
    }
}

// REQ-LEDGER-004: while it cannot be told whether the join has to be signed nothing goes, and the setting is what is said.
#[test]
fn a_join_waits_for_a_setting_that_is_no_boolean() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    apart(&two);
    let (before, asked) = (two.refs(), signer.asked().len());
    signer.set("register.sign", "perhaps");
    for more in [&["--restore"][..], &["--restore", "--dry-run"]] {
        let one = two.sync(&two.a, more, 2);
        assert_eq!(text(&one, "published"), "not signed", "{more:?}");
        assert!(text(&one, "error").contains("register.sign"), "{one:?}");
        assert_eq!((two.refs(), two.a.error()), (before.clone(), None));
    }
    assert_eq!(signer.asked().len(), asked);
}
