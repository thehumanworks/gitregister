//! What `transcript --fetch` says of a remote: a word of its own in the message and in `error`, and Git's words on standard error
//! alone (DECISIONS D93); and fetching on a file system without locks.

use register_core::sync::MAX_WORDS_BYTES;

use super::world::*;
use crate::git;
use crate::plant;
use crate::recorded::key;
use crate::run_on;
use crate::support::put_program;
use crate::sync::Two;

/// Asks in both forms while the remote cannot serve it. Gives the lines of Git and the sentence of gitregister, which is `error` too.
#[track_caller]
fn told(two: &Two) -> (Vec<String>, String) {
    let ran = two.run(&two.b, &FETCH);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    let (git, own) = apart(&ran.err);
    assert_eq!(own.len(), 1, "{}", ran.err);
    let json = two.run(&two.b, &[&FETCH[..], &["--json"]].concat());
    assert_eq!(json.status, 2);
    let document = json.json();
    let error = word(&document, &["error"]).unwrap();
    assert_eq!(own, [format!("gitregister: {error}")]);
    assert!(!json.out.contains("Git: ") && !json.out.contains("fatal"));
    (git.into_iter().map(str::to_string).collect(), error.into())
}

// REQ-NFR-009, REQ-SYNC-007, DECISIONS D93: Git names the address, and a program that reads `error` does not get it.
#[test]
fn what_git_says_is_not_in_the_error() {
    let two = plain();
    let url = "file:///nowhere/secret-project/repo.git";
    git(&two.b.code, &["remote", "set-url", "origin", url]);
    let (git, error) = told(&two);
    assert!(git[0].starts_with("  Git: fatal: ") && git[0].contains("secret-project"));
    assert!(!error.contains("nowhere") && !error.contains("secret"));
    assert!(error.contains("origin: unreachable: There is no Git repository at the address"));
}

// REQ-PRIV-001, REQ-NFR-009: an address with a password. The words are held back whole, and the sentence says so.
#[test]
fn an_address_with_a_password_is_in_no_message() {
    let two = plain();
    // Git itself prints it, and no program is started.
    let url = "git://ada:Zq7Zq7%2Fxyzzy1@127.0.0.1:1/x";
    git(&two.b.code, &["remote", "set-url", "origin", url]);
    let (git, error) = told(&two);
    assert!(git.is_empty(), "{git:?}");
    for part in ["ada", "Zq7", "xyzzy1", "127.0.0.1"] {
        assert!(!error.contains(part), "{error}");
    }
    assert!(error.contains("origin: unreachable:") && error.contains("its words are held back"));
}

// REQ-NFR-008, REQ-NFR-009: the look has an answer, and at the fetch the remote says very much. It is cut as that of `fetch` is, and
// is shown also when the next remote has the transcript.
#[test]
fn what_a_remote_says_is_cut() {
    let two = plain();
    let long = "\u{e9}".repeat(3 * MAX_WORDS_BYTES);
    let program = two.b.dir.at("pack");
    // Of two connections the first is that of the look. The ledger has not moved, so the next one is that of the session.
    let script = format!(
        "echo run >> \"$0.runs\"\nif [ $(( $(wc -l < \"$0.runs\") % 2 )) -eq 0 ]; then echo 'x{long}' >&2; exit 1; fi\nexec git upload-pack '{}'",
        two.remote
    );
    put_program(&program, format!("#!/bin/sh\n{script}\n"), 0o755);
    let key = "remote.origin.uploadpack";
    git(&two.b.code, &["config", key, &program]);
    let ran = two.run(&two.b, &FETCH);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    let (git_lines, own) = apart(&ran.err);
    let words = git_lines[0].strip_prefix("  Git: ").unwrap();
    // No character is cut apart: the `x` leaves an odd byte.
    assert_eq!(words, format!("x{}", &long[..MAX_WORDS_BYTES - 2]));
    assert_eq!(git_lines.len(), 1);
    assert!(own.len() == 1 && !own[0].contains('\u{e9}'));

    let zulu = second(&two.b, "zulu");
    mirror(&two.remote, &zulu);
    git(&two.b.code, &["config", "register.zulu.fetch", "true"]);
    let _ = std::fs::remove_file(format!("{program}.runs"));
    let ran = two.run(&two.b, &FETCH);
    assert_eq!((ran.status, ran.out), (0, two.a.ok(&READ)), "{}", ran.err);
    assert_eq!(apart(&ran.err).0, [format!("  Git: {words}")]);
}

// REQ-LEDGER-002, REQ-SYNC-007, REQ-NFR-009, ARCHITECTURE section 5.5: what a merge that was cut had brought is told beside the transcript, once
// and with the name of the remote, also when the remote does not answer then. Standard output has the transcript alone.
#[test]
fn a_merge_that_was_cut_is_told_beside_the_transcript() {
    let two = plain();
    two.a.did("codex:4", "another one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    cuts_a_merge(&two, &two.b);
    let saved = two.b.dir.at("cut");
    crate::copy(&two.b.register(), &saved);
    let told = [
        "gitregister: origin: an earlier run was cut short while it merged its ledger, and that merge was finished first.",
        "gitregister: origin: arrived: 1 link, 1 session record.",
    ];
    let ran = two.run(&two.b, &FETCH);
    assert_eq!((ran.status, ran.out), (0, two.a.ok(&READ)), "{}", ran.err);
    assert_eq!(ran.err.lines().collect::<Vec<_>>(), told);
    assert!(!is_cut(&two.b));

    crate::copy(&saved, &two.b.register());
    let url = "file:///nowhere/repo.git";
    git(&two.b.code, &["remote", "set-url", "origin", url]);
    let ran = two.run(&two.b, &FETCH);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    let (_, own) = apart(&ran.err);
    assert_eq!(own[..2], told, "{}", ran.err);
    assert!(own.len() == 3 && own[2].contains("origin: unreachable"));
    assert!(!is_cut(&two.b));
    // It is over.
    assert_eq!(apart(&two.run(&two.b, &FETCH).err).1, own[2..]);
}

// REQ-SYNC-006, REQ-NFR-007, REQ-NFR-009: the merge that was cut cannot be ended, because a newer version keeps the file of the purge that it
// brings. The remote is passed over before it is asked, for the reason that `fetch` gives, and nothing of it comes in.
#[test]
fn a_merge_that_cannot_be_ended_ends_the_remote() {
    let two = plain();
    let id = key(SESSION).id().as_str().to_string();
    let file = format!("{}/state/purging/{id}", two.b.register());
    assert_eq!(two.run(&two.a, &["purge", SESSION]).status, 0);
    cuts_a_merge(&two, &two.b);
    crate::write(&file, b"{\"t\":\"purging\",\"v\":99}");
    let of_fetch = two.run(&two.b, &["fetch"]);
    let error = two.b.error();
    let (ran, commands) = asked(&two, &two.b, &FETCH);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    // It is the sentence of `fetch`.
    let why = "codex:1 was purged there, and what waits of that deletion here was written by a newer gitregister";
    assert!(of_fetch.err.contains(why), "{}", of_fetch.err);
    let expected = format!("origin: incomplete: {why}");
    assert!(ran.err.contains(&expected), "{}", ran.err);
    assert!(!went_out(&two, &commands), "{commands:#?}");
    assert_eq!(two.b.error(), error);
    assert!(is_cut(&two.b) && !holds(&two.b, MARKER));
}

// REQ-SYNC-006, REQ-NFR-009, ARCHITECTURE section 5.5: the same for a merge that was cut since the look. The reason goes away behind the hold,
// and this run has ended the remote all the same, as after a fetch of its ledger that failed.
#[test]
fn a_merge_that_cannot_be_ended_in_the_hold_ends_the_remote() {
    let two = plain();
    let [before, cut] = ["before", "cut"].map(|name| two.b.dir.at(name));
    let register = two.b.register();
    crate::copy(&register, &before);
    let mut machine = two.machine(&two.b);
    assert_eq!(run_on(&FETCH, &mut machine).status, 0);
    let requests = machine.locked;
    drop(machine);
    crate::copy(&before, &register);
    let remote = two.b.dir.at("before.git");
    crate::copy(&two.remote, &remote);
    assert_eq!(two.run(&two.a, &["purge", SESSION]).status, 0);
    cuts_a_merge(&two, &two.b);
    let file = format!("state/purging/{}", key(SESSION).id().as_str());
    crate::copy(&register, &cut);
    crate::write(&format!("{cut}/{file}"), b"{\"t\":\"purging\",\"v\":99}");
    crate::copy(&before, &register);
    crate::copy(&remote, &two.remote);

    let code = register.clone();
    let mut machine = at_request(&two, &two.b, requests, move || crate::copy(&cut, &code));
    // What was fetched is removed at the end of the try.
    machine.before_git = Some(Box::new(move |args| {
        if args.contains(&"gc") {
            let _ = std::fs::remove_file(format!("{register}/{file}"));
        }
    }));
    let ran = run_on(&FETCH, &mut machine);
    machine.before_git = None;
    drop(machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    let why = "origin: incomplete: codex:1 was purged there, and what waits of that deletion";
    assert!(ran.err.contains(why), "{}", ran.err);
    assert!(!holds(&two.b, MARKER) && refs_of(&two.b, SESSION).is_empty());
    // The next one ends it.
    let said = two.run(&two.b, &FETCH).err;
    assert!(said.contains("codex:1 was purged at") && !is_cut(&two.b));
}

// REQ-PRIV-002, REQ-NFR-009, D94. A writer can bring the session without a lock.
// It must check for the lock file of Git before every fetch into the store.
#[test]
fn a_fetch_without_locks_waits_for_the_lock_file_of_git() {
    let two = plain();
    two.b.ok(&["share", "origin", "all"]);
    two.a.did("codex:88", "a ledger change", 2, "HEAD");
    two.sync(&two.a, &[], 0);
    let path = format!("{}/refs/register/ledger.lock", two.b.store());
    crate::write(&path, b"");
    for command in [&FETCH[..], &["fetch"], &["sync"]] {
        let mut machine = two.machine(&two.b);
        machine.without_locks = true;
        let ran = run_on(command, &mut machine);
        assert_eq!(ran.status, 2, "{ran:?}");
        assert!(
            ran.err.contains("repair --nothing-running")
                || ran.out.contains("repair --nothing-running"),
            "{ran:?}"
        );
        assert!(
            !machine.git.iter().any(|one| one.contains(" fetch ")),
            "{:?}",
            machine.git
        );
        assert!(std::fs::exists(&path).unwrap());
    }
    assert!(!holds(&two.b, MARKER) && refs_of(&two.b, SESSION).is_empty());
    std::fs::remove_file(path).unwrap();
    let mut machine = two.machine(&two.b);
    machine.without_locks = true;
    let ran = run_on(&FETCH, &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(ran.out.contains(MARKER));
}

// REQ-PRIV-002, D94. A lock can be unavailable even after an earlier request succeeded.
#[test]
fn a_fetch_can_go_on_when_locks_are_unavailable_later() {
    let two = plain();
    let saved = two.b.dir.at("saved");
    crate::copy(&two.b.register(), &saved);
    let mut machine = two.machine(&two.b);
    let first = run_on(&FETCH, &mut machine);
    assert_eq!(first.status, 0);
    let requests = machine.locked;
    drop(machine);
    assert!(requests > 0);
    for number in 1..=requests {
        crate::copy(&saved, &two.b.register());
        let mut machine = two.machine(&two.b);
        machine.without_locks_from = Some(number);
        let ran = run_on(&FETCH, &mut machine);
        assert_eq!(
            (ran.status, ran.out.as_str()),
            (0, first.out.as_str()),
            "{number}: {ran:?}"
        );
        assert!(holds(&two.b, MARKER), "{number}");
    }
}

// REQ-LEDGER-005, REQ-SYNC-006, DECISIONS D93: a remote chooses the names of the files in its ledger. None is in what any of the three
// commands says that read the ledger, nor in `error`.
#[test]
fn a_name_that_the_remote_chose_is_in_no_message() {
    const NAME: &str = "EVILNAME-https:--x";
    let two = plain();
    let ledger = "refs/register/ledger";
    let old = git(&two.remote, &["rev-parse", ledger]).trim().to_string();
    let parent = register_core::ids::CommitId::new(&old).unwrap();
    let list = git(&two.remote, &["ls-tree", "-r", ledger]);
    let with =
        |more: &str| plant::git_with(&two.remote, &["mktree"], format!("{more}\n").as_bytes());
    let top = git(&two.remote, &["ls-tree", ledger]);
    let blob = list.split_whitespace().nth(2).unwrap();
    let commit = |tree: &str, parent: &str| {
        let author = ["-c", "user.name=a", "-c", "user.email=a@example.test"];
        let commit = ["commit-tree", tree.trim(), "-p", parent, "-m", "x"];
        let made = plant::git_with(&two.remote, &[&author[..], &commit].concat(), b"");
        made.trim().to_string()
    };
    // A file that no ledger has; one that is there no more; and a commit in the place of a file.
    let file = commit(
        &with(&format!("{top}100644 blob {blob}\t{NAME}")),
        parent.as_str(),
    );
    let gone = commit(&with(top.trim_end()), &file);
    let link = with(&format!("{top}160000 commit {old}\t{NAME}"));
    let link = commit(&link, parent.as_str());
    for (theirs, says) in [
        (
            file,
            "one of its files: a ledger has no file at such a path",
        ),
        (gone, "one of its files: removed by this commit"),
        (link, "one of its files"),
    ] {
        git(&two.remote, &["update-ref", ledger, &theirs]);
        for command in [&["fetch", "origin"][..], &["sync", "origin"], &FETCH] {
            for more in [&[][..], &["--json"]] {
                let ran = two.run(&two.b, &[command, more].concat());
                assert_eq!(ran.status, 2, "{command:?}");
                let all = format!("{}{}", ran.out, ran.err);
                assert!(all.contains(says), "{command:?}: {all}");
                assert!(!all.contains("EVILNAME"), "{command:?}: {all}");
            }
        }
        assert!(refs_of(&two.b, SESSION).is_empty());
    }
}

// REQ-SYNC-007, REQ-NFR-009. A diagnostic about one failing remote must not be
// mistaken for a failure of another. The words of both stay out of the document.
#[test]
fn git_names_each_remote_whose_words_it_passes_on() {
    let two = plain();
    let code = &two.b.code;
    git(
        code,
        &["remote", "set-url", "origin", "file:///nowhere/from-first"],
    );
    git(
        code,
        &["remote", "add", "zulu", "file:///nowhere/from-second"],
    );
    git(code, &["config", "register.zulu.fetch", "true"]);
    let (lines, error) = told(&two);
    for (name, word) in [("origin", "from-first"), ("zulu", "from-second")] {
        let named = format!("  Git: {name}: ");
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with(&named) && line.contains(word)),
            "{lines:?}"
        );
        assert!(!error.contains(word));
    }
    assert!(
        lines
            .iter()
            .all(|line| line.starts_with("  Git: origin: ") || line.starts_with("  Git: zulu: "))
    );
}
