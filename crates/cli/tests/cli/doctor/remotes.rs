//! What `doctor` says of sharing: a line for each thing that is wrong, and none when all is well.

use std::fs;
use std::os::unix::fs::symlink;

use super::{check, expect};
use crate::processes::{Counted, gits};
use crate::sync::Two;
use crate::{Ran, git, run_on};

fn doctor(two: &Two) -> Ran {
    run_on(&["doctor"], Counted::new(&two.a, &two.git).host())
}

/// The names of the lines about sharing.
fn lines(ran: &Ran) -> Vec<&str> {
    let names = ran
        .out
        .lines()
        .filter(|line| !line.starts_with("      fix: "));
    let names = names.map(|line| line[6..18].trim_end());
    names
        .filter(|name| ["remote", "signing"].contains(name))
        .collect()
}

fn state(two: &Two, name: &str) -> String {
    format!("{}/state/remotes/origin/{name}", two.a.register())
}

// REQ-INST-003: nothing is shared, or all of it is in order: there is no line, whatever is remembered of the last sync.
#[test]
fn sharing_that_is_in_order_has_no_line() {
    let two = Two::new(gits()[0].clone());
    assert_eq!(lines(&doctor(&two)), [""; 0]);
    two.a.ok(&["share", "origin", "all"]);
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    assert_eq!(lines(&doctor(&two)), [""; 0]);
}

// REQ-INST-003, REQ-SYNC-002, REQ-SYNC-007: a consent that does not cover what the configuration says now.
#[test]
fn a_consent_that_does_not_stand_is_named() {
    let two = Two::new(gits()[0].clone());
    git(&two.a.code, &["config", "register.origin.share", "ledger"]);
    let fix = "run 'gitregister share origin <level>' to agree, or 'gitregister share origin none'";
    expect(
        &doctor(&two),
        "remote",
        "warn",
        "register.origin.share is set and does not count: ",
        Some(fix),
    );

    let two = Two::sharing("ledger", gits()[0].clone());
    let other = two.a.dir.at("other.git");
    git("/", &["init", "-q", "--bare", &other]);
    git(
        &two.a.code,
        &[
            "remote",
            "set-url",
            "origin",
            &format!("file://user:PLANTED@{other}"),
        ],
    );
    let ran = doctor(&two);
    let fix =
        "run 'gitregister share origin': it shows what would be shared and where, and agrees to it";
    expect(
        &ran,
        "remote",
        "warn",
        "nothing goes to origin any more: ",
        Some(fix),
    );
    assert!(!ran.out.contains("PLANTED"), "{}", ran.out);
}

// REQ-INST-003, REQ-SYNC-005: a remote that cannot be pushed to safely, as one with two URLs.
#[test]
fn a_remote_that_nothing_can_be_sent_to_is_named() {
    let two = Two::sharing("ledger", gits()[0].clone());
    git(
        &two.a.code,
        &["remote", "set-url", "--add", "--push", "origin", "/one"],
    );
    git(
        &two.a.code,
        &["remote", "set-url", "--add", "--push", "origin", "/two"],
    );
    let fix = "do that, then run 'gitregister share origin' to see whether it is as you agreed";
    let start = "something is to be shared with origin, and nothing can be sent there: ";
    expect(&doctor(&two), "remote", "fail", start, Some(fix));
}

// REQ-INST-003, REQ-SYNC-008: `auto` without a hook that calls gitregister does nothing.
#[test]
fn auto_without_a_hook_is_named() {
    let two = Two::sharing("ledger", gits()[0].clone());
    git(&two.a.code, &["config", "register.origin.auto", "true"]);
    let found = "register.origin.auto is set, and no pre-push hook of gitregister is in effect, so no push to it is followed by a sync";
    expect(
        &doctor(&two),
        "remote",
        "warn",
        found,
        Some("run 'gitregister init'"),
    );
    git(&two.a.code, &["config", "register.origin.auto", "false"]);
    assert_eq!(lines(&doctor(&two)), [""; 0]);
}

// REQ-INST-003, REQ-NFR-007: state files that this version does not read, or not through a link.
#[test]
fn state_files_that_cannot_be_used_are_named() {
    let two = Two::sharing("ledger", gits()[0].clone());
    two.sync(&two.a, &[], 0);
    fs::write(state(&two, "error"), "PLANTED").unwrap();
    let fix = "run 'gitregister sync origin', which takes it away and tries again";
    let found = "the note of why the last sync with origin failed is damaged, or a newer gitregister wrote it";
    let ran = doctor(&two);
    expect(&ran, "remote", "warn", found, Some(fix));
    assert!(!ran.out.contains("PLANTED"));
    fs::remove_file(state(&two, "error")).unwrap();

    fs::write(state(&two, "trusted"), "PLANTED").unwrap();
    let fix = "update gitregister if there is a newer one; otherwise 'gitregister sync --accept origin' takes the ledger that is there now as the new start";
    let found =
        "the note of what was accepted from origin is damaged, or a newer gitregister wrote it";
    expect(&doctor(&two), "remote", "fail", found, Some(fix));

    let directory = state(&two, "");
    let directory = directory.trim_end_matches('/');
    fs::rename(directory, two.a.dir.at("away")).unwrap();
    symlink(two.a.dir.at("away"), directory).unwrap();
    let ran = doctor(&two);
    let (result, found, _) = check(&ran, "remote");
    assert_eq!(result, "fail");
    let link = format!("{directory:?} is a symbolic link");
    assert!(ran.out.contains(&link), "{found}");
}

// REQ-INST-003, REQ-PRIV-002: a file of a deletion that cannot be read keeps that deletion waiting.
#[test]
fn a_damaged_deletion_is_named() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let path = format!("{}/state/purging/{}", two.a.register(), "a".repeat(64));
    crate::write(&path, b"PLANTED");
    let found = format!(
        "{path:?} is damaged, or a newer gitregister wrote it, so the deletion in it waits"
    );
    let fix = "update gitregister if there is a newer one; otherwise purge the session again with 'gitregister purge <session>', which writes the file anew";
    expect(&doctor(&two), "remote", "fail", &found, Some(fix));
}

// REQ-INST-003, REQ-LEDGER-004: commits are to be signed and Git can find no key, so nothing could be published.
#[test]
fn a_key_that_is_missing_is_named() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    assert_eq!(lines(&doctor(&two)), [""; 0]);
    signer.unset("user.signingkey");
    let fix = "name your key with 'git config --global user.signingKey <key>', or publish without a signature with 'git config register.sign false'";
    let found = "commits are to be signed, and the settings name no key that Git could find, so sync sends nothing";
    expect(&doctor(&two), "signing", "fail", found, Some(fix));
    // For SSH a program can name it, and nobody runs that here to see.
    signer.set("gpg.ssh.defaultKeyCommand", "ssh-add -L");
    assert_eq!(lines(&doctor(&two)), [""; 0]);
    signer.unset("gpg.ssh.defaultKeyCommand");
    two.a.ok(&["share", "origin", "none"]);
    assert_eq!(lines(&doctor(&two)), [""; 0]);
}
