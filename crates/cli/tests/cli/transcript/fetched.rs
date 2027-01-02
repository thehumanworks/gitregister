//! `transcript --fetch`: a session that only others captured is got when somebody asks for it, and never else (REQ-SYNC-007).

use super::world::*;
use crate::plant::{self, session_files};
use crate::processes::gits;
use crate::support::Footprint;
use crate::sync::{refs, session_name};
use crate::{git, run_on};

// REQ-SYNC-007, REQ-NFR-009: without the option nothing is asked of a remote, and the message has the command that asks. With it the
// transcript is printed, and from then on it is here.
#[test]
fn a_transcript_is_fetched_when_somebody_asks_for_it() {
    for git_program in gits() {
        let two = shared(git_program);
        let (ran, git) = asked(&two, &two.b, &READ);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert!(!went_out(&two, &git), "{git:#?}");
        let command = "'gitregister transcript codex:1 --fetch'";
        for part in ["is not here", "origin", command] {
            assert!(ran.err.contains(part), "{part}: {}", ran.err);
        }
        assert!(refs_of(&two.b, SESSION).is_empty());
        let before = two.b.ok(&["show", "HEAD"]);
        assert!(before.contains("not here") && !before.contains(MARKER));

        let expected = two.a.ok(&READ);
        assert!(expected.contains(MARKER));
        assert_eq!(prints(&two, &two.b, &FETCH), expected);
        // It is here now, with the option and without it.
        for again in [&READ[..], &FETCH] {
            let (ran, git) = asked(&two, &two.b, again);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""));
            assert_eq!(ran.out, expected);
            assert!(!went_out(&two, &git), "{git:#?}");
        }
        let after = two.b.ok(&["show", "HEAD"]);
        assert!(
            after.contains(MARKER) && !after.contains("not here"),
            "{after}"
        );
        let list = two.b.ok(&["sessions"]);
        assert!(list.contains("  here") && list.contains(MARKER), "{list}");
        let status = two.b.ok(&["status"]);
        assert!(
            status.contains("1 session, 0 without a transcript here"),
            "{status}"
        );
    }
}

// REQ-SYNC-007, REQ-SYNC-006, REQ-STORE-004: it goes into the store under the name of the remote, and nowhere else.
#[test]
fn a_fetched_transcript_is_kept_under_the_name_of_its_remote() {
    for git_program in gits() {
        let two = shared(git_program);
        let (before, there) = (Footprint::of(&two.b.code), refs(&two.remote, "refs/"));
        prints(&two, &two.b, &FETCH);
        assert_eq!(Footprint::of(&two.b.code), before);
        assert_eq!(refs(&two.remote, "refs/"), there);
        assert_eq!(refs_of(&two.b, SESSION), [kept_as("origin", SESSION)]);
        let kept = refs(&two.b.store(), &kept_as("origin", SESSION));
        assert_eq!(Some(kept[0].1.clone()), two.session_on_remote(SESSION));
        let verified = two.b.run(&["verify", "--full"]);
        assert_eq!(verified.status, 0, "{}", verified.out);
    }
}

// REQ-SYNC-007, REQ-PRIV-001: who read a transcript does not send it on, also not to a remote that may have every transcript.
// model: Sharing.OnlyOwnTranscriptsAreSent
#[test]
fn a_fetched_transcript_is_not_sent_on() {
    for git_program in gits() {
        let two = shared(git_program);
        prints(&two, &two.b, &FETCH);
        let beta = second(&two.b, "beta");
        two.b.ok(&["share", "beta", "all"]);
        two.b.did("codex:2", "of my own", 1, "HEAD");
        for _ in 0..2 {
            let ran = two.run(&two.b, &["sync", "beta"]);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        }
        let names: Vec<String> = refs(&beta, "refs/register/sessions/")
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, [session_name("codex:2")]);
        // It stays readable here.
        assert!(prints(&two, &two.b, &READ).contains(MARKER));
    }
}

// REQ-SYNC-007, REQ-NFR-009: a remote that cannot be reached is passed over, and the output says so.
#[test]
fn the_next_remote_is_asked_when_one_cannot_be_reached() {
    for git_program in gits() {
        let two = shared(git_program);
        let alpha = second(&two.b, "alpha");
        mirror(&two.remote, &alpha);
        assert_eq!(two.run(&two.b, &["fetch", "alpha"]).status, 0);
        std::fs::rename(&alpha, format!("{alpha}.away")).unwrap();
        let (ran, _) = asked(&two, &two.b, &FETCH);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert_eq!(ran.out, two.a.ok(&READ));
        let (of_git, own) = apart(&ran.err);
        assert_eq!((own.len(), of_git.is_empty()), (1, false), "{}", ran.err);
        assert!(own[0].contains("alpha: unreachable"), "{}", ran.err);
        assert_eq!(refs_of(&two.b, SESSION), [kept_as("origin", SESSION)]);

        // With nobody to serve it, each remote that was asked has its answer.
        git(
            two.b.store(),
            &["update-ref", "-d", &kept_as("origin", SESSION)],
        );
        git(&two.remote, &["update-ref", "-d", &session_name(SESSION)]);
        let said = says(&two, &two.b, &FETCH);
        for part in ["alpha: unreachable", "origin: no such ref"] {
            assert!(said.contains(part), "{part}: {said}");
        }
        let ran = two.run(&two.b, &[&FETCH[..], &["--json"]].concat());
        assert_eq!(ran.status, 2);
        let json = ran.json();
        assert_eq!(word(&json, &["transcript", "state"]), Some("not here"));
        assert!(
            word(&json, &["error"])
                .unwrap()
                .contains("origin: no such ref")
        );
    }
}

// REQ-SYNC-007: first the remotes whose ledger names the session, and nobody after the one that has it.
#[test]
fn a_remote_that_knows_the_session_is_asked_and_no_other() {
    let two = plain();
    let alpha = second(&two.b, "alpha");
    git(&two.b.code, &["config", "register.alpha.fetch", "true"]);
    let (ran, commands) = asked(&two, &two.b, &FETCH);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    // The look, and the one that follows the fetch.
    let looks = commands.iter().filter(|one| one.contains("ls-remote"));
    let looks: Vec<_> = looks.collect();
    assert_eq!(looks.len(), 2, "{commands:#?}");
    assert!(looks.iter().all(|one| one.contains(" origin ")));
    assert!(refs(&alpha, "refs/register/").is_empty());
    // And one fetch: what else there is of the register is not brought.
    let fetches = commands.iter().filter(|one| one.contains(" fetch "));
    assert_eq!(fetches.count(), 1, "{commands:#?}");
}

// REQ-SYNC-007: only remotes that are enabled for `fetch` are asked, and without one nobody is.
#[test]
fn without_a_remote_to_fetch_from_nobody_is_asked() {
    let two = plain();
    git(&two.b.code, &["config", "register.origin.fetch", "false"]);
    for arguments in [&READ[..], &FETCH] {
        let (ran, commands) = asked(&two, &two.b, arguments);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert!(!went_out(&two, &commands), "{commands:#?}");
        assert!(
            ran.err.contains("'gitregister import <file>'"),
            "{}",
            ran.err
        );
    }
    assert!(says(&two, &two.b, &FETCH).contains("'gitregister fetch <remote>'"));
}

// REQ-SYNC-007, REQ-NFR-003: a clone without the older commits, and one without file contents.
#[test]
fn a_shallow_and_a_partial_clone_read_a_transcript_too() {
    for git_program in gits() {
        let two = recorded(git_program);
        let expected = two.a.ok(&READ);
        for (name, option) in [("shallow", "--depth=1"), ("partial", "--filter=blob:none")] {
            let one = clone(&two, name, option);
            let before = Footprint::of(&one.code);
            let said = says(&two, &one, &READ);
            assert!(
                said.contains("--fetch") && said.contains("origin"),
                "{said}"
            );
            assert_eq!(prints(&two, &one, &FETCH), expected, "{name}");
            let (ran, git) = asked(&two, &one, &READ);
            assert_eq!((ran.status, ran.out.as_str()), (0, expected.as_str()));
            assert!(!went_out(&two, &git), "{name}: {git:#?}");
            assert_eq!(refs_of(&one, SESSION), [kept_as("origin", SESSION)]);
            assert_eq!(Footprint::of(&one.code), before, "{name}");
            let shown = two.run(&one, &["show", "HEAD"]);
            assert!(shown.out.contains(MARKER), "{}", shown.out);
        }
    }
}

// REQ-SYNC-007, DECISIONS D78: the first clone worked on and synced after the second one fetched. The ledger comes first then, so
// that the newer transcript is not taken for a false one.
// model: Sharing.NoHonestTranscriptIsRefused
#[test]
fn a_transcript_that_is_newer_than_the_ledger_is_not_refused() {
    for git_program in gits() {
        let two = shared(git_program);
        two.a
            .did(SESSION, &format!("{MARKER} is what I ask for"), 4, "HEAD");
        two.sync(&two.a, &[], 0);
        let expected = two.a.ok(&READ);
        assert_eq!(expected.matches("More.").count(), 3, "{expected}");
        assert_eq!(prints(&two, &two.b, &FETCH), expected);
        assert_eq!(two.a.snapshots(SESSION), two.b.snapshots(SESSION));
    }
}

// REQ-SYNC-007, DECISIONS D78: the entry of a transcript arrives on the remote after the look at it. The second look finds that the
// ledger moved, and begins again.
// model: Sharing.NoHonestTranscriptIsRefused
#[test]
fn an_entry_that_comes_between_two_looks_is_seen() {
    let two = plain();
    let requests = {
        let saved = two.b.dir.at("saved");
        crate::copy(&two.b.register(), &saved);
        let mut machine = two.machine(&two.b);
        run_on(&FETCH, &mut machine);
        crate::copy(&saved, &two.b.register());
        machine.locked
    };
    // The remote has the newer tree and still the older ledger.
    let ledger = git(&two.remote, &["rev-parse", "refs/register/ledger"]);
    two.a
        .did(SESSION, &format!("{MARKER} is what I ask for"), 4, "HEAD");
    two.sync(&two.a, &[], 0);
    let newer = git(&two.remote, &["rev-parse", "refs/register/ledger"]);
    let points = |to: &str| {
        git(
            &two.remote,
            &["update-ref", "refs/register/ledger", to.trim()],
        )
    };
    points(&ledger);
    let (remote, newer) = (two.remote.clone(), newer.trim().to_string());
    // Just before the last lock, which is that of the fetch of the transcript.
    let mut machine = at_request(&two, &two.b, requests, move || {
        git(&remote, &["update-ref", "refs/register/ledger", &newer]);
    });
    let ran = run_on(&FETCH, &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(ran.out, two.a.ok(&READ));
}

// REQ-SYNC-006: the ref on the remote moves after the look. What is fetched then is not judged by the old look, and nothing of what
// was brought for it stays.
#[test]
fn a_ref_that_moves_after_the_look_is_looked_at_again() {
    let two = plain();
    let old = two.session_on_remote(SESSION).unwrap();
    two.a
        .did(SESSION, &format!("{MARKER} is what I ask for"), 4, "HEAD");
    two.sync(&two.a, &[], 0);
    let new = two.session_on_remote(SESSION).unwrap();
    let name = session_name(SESSION);
    let mut last = 0;
    // Right after the look first, and then at each request for the lock. No request comes before the look.
    for number in 0..20 {
        let register = two.b.dir.at("saved");
        if number == 0 {
            crate::copy(&two.b.register(), &register);
        }
        crate::copy(&register, &two.b.register());
        git(&two.remote, &["update-ref", &name, &old]);
        let point = ["update-ref".to_string(), name.clone(), new.clone()];
        let remote = two.remote.clone();
        let moves = move || {
            git(&remote, &point.each_ref().map(String::as_str));
        };
        let mut machine = match number {
            0 => after_look(&two, &two.b, 1, moves),
            _ => at_request(&two, &two.b, number, moves),
        };
        let ran = run_on(&FETCH, &mut machine);
        if two.session_on_remote(SESSION).as_ref() == Some(&old) {
            last = number;
            break;
        }
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{number}");
        assert_eq!(ran.out, two.a.ok(&READ), "{number}");
        assert_eq!(refs(&two.b.store(), &kept_as("origin", SESSION))[0].1, new);
    }
    assert!(last > 1, "{last}");
}

// REQ-NFR-002, REQ-SYNC-007: two current states, of which a remote has one: the one that readers show is asked for of the next remote.
#[test]
fn a_remote_that_lacks_the_state_that_is_shown_does_not_end_the_search() {
    let two = plain();
    let (short, short_text) = captured(&two.a, SESSION);
    // Another clone captured the session too, and its state is longer.
    let c = crate::Fixture::with_store("sha1");
    c.did(SESSION, &format!("{MARKER} seen elsewhere"), 6, "HEAD");
    let (long, long_text) = captured(&c, SESSION);
    let files = |manifest, text: &[u8]| session_files(manifest, text);
    let ends = |manifest: &register_core::record::Manifest| manifest.body().ended().seconds();
    two.b.add(vec![crate::make::entry(&long)]);
    let beta = second(&two.b, "beta");
    git(&two.b.code, &["config", "register.beta.fetch", "true"]);
    put(&beta, SESSION, ends(&long), &files(&long, &long_text));
    put(
        &two.remote,
        SESSION,
        ends(&short),
        &files(&short, &short_text),
    );
    let (ran, _) = asked(&two, &two.b, &FETCH);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(ran.out.contains("seen elsewhere"), "{}", ran.out);
    assert!(ran.err.contains("diverged"), "{}", ran.err);
    let both = [kept_as("beta", SESSION), kept_as("origin", SESSION)];
    assert_eq!(refs_of(&two.b, SESSION), both);
    // The other one came with it, and needs no remote any more.
    let id = short.snapshot_id().as_str();
    let of_other = [&FETCH[..], &["--snapshot", &id[..12]]].concat();
    let (ran, commands) = asked(&two, &two.b, &of_other);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(ran.out.contains("is what I ask for"));
    assert!(!went_out(&two, &commands));
}

// REQ-SYNC-007: a session that was captured after the last `fetch` is not in the ledger here. Whoever has its key gets it: the ledger
// of the remote comes first. One that nobody has stays unknown.
#[test]
fn a_session_that_the_ledger_does_not_name_yet_is_asked_for() {
    let two = plain();
    two.a.did("codex:9", "seen later", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    let later = ["transcript", "codex:9"];
    assert!(says(&two, &two.b, &later).contains("never captured"));
    let later = ["transcript", "codex:9", "--fetch"];
    assert!(prints(&two, &two.b, &later).contains("seen later"));
    let nobody = says(&two, &two.b, &["transcript", "codex:10", "--fetch"]);
    for part in ["never captured", "origin: no such ref"] {
        assert!(nobody.contains(part), "{part}: {nobody}");
    }
}

// REQ-SYNC-007, REQ-NFR-009: what is wrong with one place where a transcript is kept does not hide that another one has it whole.
#[test]
fn a_damaged_copy_does_not_hide_a_whole_one() {
    let two = plain();
    prints(&two, &two.b, &FETCH);
    let (manifest, text) = captured(&two.a, SESSION);
    let longer = [&text[..], b"more"].concat();
    let store = two.b.store();
    plant::session_commit(&store, &manifest, &longer);
    assert_eq!(refs_of(&two.b, SESSION).len(), 2);
    assert_eq!(prints(&two, &two.b, &READ), two.a.ok(&READ));
    assert!(two.b.ok(&["show", "HEAD"]).contains(MARKER));
    // Alone it is damage, and no state of the session.
    git(&store, &["update-ref", "-d", &kept_as("origin", SESSION)]);
    assert!(says(&two, &two.b, &READ).contains("is damaged"));
    assert!(two.b.ok(&["sessions"]).contains("damaged"));
}

// REQ-SYNC-007: the transcript is in the store in its own right: nothing of the code repository or of the remote is needed for it.
#[test]
fn a_transcript_that_the_code_repository_has_is_whole_in_the_store() {
    let two = plain();
    // Somebody fetched the refs of the register by hand.
    let by_hand = "+refs/register/*:refs/byhand/*";
    git(&two.b.code, &["fetch", "-q", "origin", by_hand]);
    prints(&two, &two.b, &FETCH);
    std::fs::rename(&two.remote, two.a.dir.at("away.git")).unwrap();
    let ids = git(
        &two.b.code,
        &["for-each-ref", "--format=%(refname)", "refs/byhand"],
    );
    for name in ids.lines() {
        git(&two.b.code, &["update-ref", "-d", name]);
    }
    git(&two.b.code, &["gc", "-q", "--prune=now"]);
    assert!(prints(&two, &two.b, &READ).contains(MARKER));
    let found = plant::git_with(&two.b.store(), &["fsck", "--connectivity-only"], b"");
    assert!(!found.contains("missing"), "{found}");
}

// REQ-STORE-007, REQ-SYNC-007, D96 point 10. The fetch of a transcript also
// writes in the store and must make room for what Git brings.
// model: Store.ACommandFailsForAReason
#[test]
fn a_fetch_beside_an_empty_file_gets_through() {
    for program in gits() {
        let two = shared(program);
        let expected = two.a.ok(&READ);
        let id = two.session_on_remote(SESSION).unwrap();
        let empty = format!("{}/objects/{}/{}", two.b.store(), &id[..2], &id[2..]);
        crate::write(&empty, b"");
        assert_eq!(prints(&two, &two.b, &FETCH), expected);
        assert_eq!(
            git(two.b.store(), &["cat-file", "-t", &id]).trim(),
            "commit"
        );
        assert_eq!(two.b.run(&["verify", "--full"]).status, 0);
    }
}
